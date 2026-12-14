import { expect, test, type Locator, type Page, type Route } from "@playwright/test";
import { readFileSync } from "node:fs";
import { chooseComboboxOption, pickerSection, startClockAt } from "./helpers";

// A real one-page PDF: the lead wizard renders previews with pdf.js.
const previewPdf = readFileSync(new URL("./fixtures/signature-preview.pdf", import.meta.url));

function json(route: Route, body: unknown, status = 200) {
  return route.fulfill({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
  });
}

type StaffMockOptions = {
  role?: string;
  email?: string;
  name?: string;
  userId?: string;
  reusedParentProfile?: boolean;
};

let generatedDocumentPayloads: Array<Record<string, unknown>> = [];

// Every staff test starts the browser clock at E2E_NOW (it runs on from there).
// The app's "today" is the Europe/Berlin date of the browser clock, so the
// mocked appointment of today never depends on the wall clock or on the time
// zone of the machine (a run around midnight, or CI in UTC between 22:00 and
// 24:00, showed the appointments page one day off the mock).
const STAFF_TODAY = "2026-10-12";

async function setDatePickerValue(input: Locator, value: string) {
  const displayValue = value.split("-").reverse().join(".");
  // The date picker is loaded lazily since 750d4035c (2026-12-09); until its chunk
  // arrives a read-only placeholder with the same id stands in and drops the value.
  await expect(input).toBeEditable();
  await input.evaluate((node, nextValue) => {
    const nativeInput = node as HTMLInputElement;
    const valueSetter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    valueSetter?.call(nativeInput, nextValue);
    nativeInput.dispatchEvent(new Event("input", { bubbles: true }));
    nativeInput.dispatchEvent(new Event("change", { bubbles: true }));
  }, displayValue);
  await expect(input).toHaveValue(displayValue);
}

async function loginAsStaff(page: Page, email: string) {
  await page.goto("/login");
  await page.locator("#email").fill(email);
  await page.locator("#password").fill("admin123");
  await page.getByRole("button", { name: /Anmelden|Войти/i }).click();
  await page.waitForURL(/\/$/, { timeout: 15_000 });
}

/**
 * Since 2026-10-23 the release step lists no "confirm the intake" blocker: «Patient
 * anlegen» completes the intake and qualifies the lead itself (owner decision).
 */
async function confirmIntakeFromRelease(wizard: Locator) {
  await wizard.getByRole("checkbox", { name: /Ich habe die Angaben geprüft/ }).check();
  await wizard.getByRole("button", { name: "Patient anlegen", exact: true }).click();
}

/**
 * A lead whose only release blocker is the unconfirmed intake, with signed consents and a verified
 * identity document. With demoAccepted specified, consent PDFs have no legal signatures and
 * only the true case supplies server-authorized DEV credit. Confirming the intake posts /qualify, which answers
 * with `qualifyBlockers` (422). Returns the recorded /qualify payloads. The specialty is chosen:
 * without one «Patient anlegen» stops at the order step, before the intake (7f1c7e30).
 */
async function mockLeadAwaitingIntakeConfirmation(page: Page, leadId: string, qualifyBlockers: string[], demoAccepted?: boolean, specialties: string[] = ["orthopedics"]) {
  const qualifyRequests: unknown[] = [];
  await page.route(`**/api/v1/leads/${leadId}/qualify`, (route) => {
    qualifyRequests.push(route.request().postDataJSON());
    return json(route, {
      error: "unprocessable_entity",
      message: "Lead is not qualification-ready",
      blocking_reasons: qualifyBlockers,
    }, 422);
  });
  await page.route(`**/api/v1/leads/${leadId}`, (route) => route.request().method() !== "GET" ? route.fallback() : json(route, {
    id: leadId, first_name: "Ready", last_name: "Lead", email: "ready.lead@example.com",
    phone: "+49 30 100002", country: "DE", street_address: "Hauptstr. 1", city: "Berlin", zip_code: "10115",
    qualification_status: "in_progress", compliance_status: demoAccepted === undefined ? "signed" : "documents_sent", date_of_birth: "1990-01-01",
    legal_sex: "female", primary_concern_text: "Orthopedic consultation",
    additional_concerns: "Initial medical history", requested_specialties: specialties, services: [],
    consent_healthcare: true, consent_privacy_practices: true, attachments: [],
    failed_outcome: { status: "none", reason: null, processed_at: null },
    readiness: {
      qualification_ready: true, conversion_ready: false, qualification_reasons: [],
      blocking_reasons: ["Lead must be qualified before conversion"],
      // «Patient anlegen» (which qualifies the lead) is enabled only with the accepted quote.
      checks: [{ key: "quote_accepted", passed: true }],
      ...(demoAccepted ? { demo_onboarding: {
        enabled: true, applied: true,
        credited_checks: ["dsgvo_document_signed", "confidentiality_release_signed"],
        request_ids: ["00000000-0000-0000-0000-000000000994"],
      } } : {}),
      steps: ["master_data", "medical", "service", "documents", "commercial", "release"]
        .map((key) => ({ key, label: key, ready: key !== "release" })),
    },
    lifecycle: { current_stage: "in_progress", stage_entered_at: null, can_convert: false, can_resolve_failed: true, history: [] },
    wizard_state: { step: "master_data" },
  }));
  const signedDocument = (suffix: string, kind: string, template: string | null) => ({
    id: `00000000-0000-0000-0000-000000000${suffix}`, lead_id: leadId, patient_id: null,
    auto_name: kind, original_filename: `${kind}.pdf`, art: kind, category: kind, status: "active",
    mime_type: "application/pdf", file_size: 2048, has_stored_file: true, is_latest_version: true,
    file_deleted_at: null, created_at: "2026-09-05T10:00:00Z", generated_template_id: template,
    compliance_kind: kind, signed_at: demoAccepted !== undefined && kind !== "identity" ? null : "2026-09-05T11:00:00Z",
  });
  await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [
    signedDocument("991", "dsgvo", "privacy_consents"),
    signedDocument("992", "confidentiality_release", "confidentiality_release"),
    signedDocument("993", "identity", null),
  ]));
  return qualifyRequests;
}

async function installStaffApiMocks(page: Page, options: StaffMockOptions = {}) {
  generatedDocumentPayloads = [];
  const role = options.role ?? "ceo";
  const email = options.email ?? "admin@gmed.de";
  const name = options.name ?? "Admin GMED";
  const userId = options.userId ?? "00000000-0000-0000-0000-000000000001";
  const translatorId = "00000000-0000-0000-0000-000000000002";
  const translatorName = "Uliana Mu";
  let portalShareActive = false;
  const documentId = "00000000-0000-0000-0000-000000000501";
  const appointmentConfirmationId = "00000000-0000-0000-0000-000000000502";
  const patientId = "00000000-0000-0000-0000-000000000301";
  await startClockAt(page);
  const appointmentDate = STAFF_TODAY;
  let nextGeneratedDocumentIndex = 1;
  let nextProviderShareIndex = 1;
  let nextTranslationRequestIndex = 1;
  let intakeCaseCreated = false;
  const prospectPatientId = "00000000-0000-0000-0000-000000000981";
  const prospectCaseId = "00000000-0000-0000-0000-000000000971";
  const prospectClinical: {
    revision: number;
    narrative: Record<string, unknown> | null;
  } & Record<"diagnoses" | "medications" | "examinations" | "procedures" | "verlauf" | "allergien" | "cave", Array<Record<string, unknown>>> = {
    revision: 1, narrative: null, diagnoses: [], medications: [], examinations: [], procedures: [], verlauf: [], allergien: [], cave: [],
  };
  let feedbackRows = [
    {
      id: "00000000-0000-0000-0000-000000001301",
      patient_id: "00000000-0000-0000-0000-000000000301",
      patient_name: "Anna Muster",
      patient_pid: "PT-001",
      appointment_id: "00000000-0000-0000-0000-000000000401",
      appointment_title: "Follow-up slot",
      provider_id: "00000000-0000-0000-0000-000000000201",
      provider_name: "Clinic Cologne",
      doctor_id: "00000000-0000-0000-0000-000000000202",
      doctor_name: "Doctor Cologne",
      patient_manager_id: "00000000-0000-0000-0000-000000000001",
      patient_manager_name: "Admin GMED",
      interpreter_id: null,
      interpreter_name: null,
      concierge_id: null,
      concierge_name: null,
      source: "patient_portal",
      status: "submitted",
      overall_score: 5,
      patient_manager_score: 5,
      interpreter_score: null,
      concierge_score: null,
      treatment_score: 5,
      doctor_score: 5,
      organization_score: 4,
      service_score: 5,
      infrastructure_score: 4,
      price_value_score: 4,
      treatment_success: "yes",
      complication_reported: false,
      nps_score: 9,
      comments: "Portal feedback from Anna.",
      improvement_notes: "Please shorten the waiting time at check-in.",
      internal_note: null,
      review_note: null,
      submitted_by_name: "Anna Portal",
      reviewed_by_name: null,
      submitted_at: "2026-04-10T09:30:00Z",
      reviewed_at: null,
    },
  ];

  const templateCatalog = {
    templates: [
      {
        id: "treatment_plan",
        label: "Behandlungsplan",
        description: "Erstellt einen patientenbezogenen Behandlungsplan.",
        art: "treatment_plan",
        category: "care_plan",
        default_auto_name: "Behandlungsplan",
        default_status: "active",
        default_visibility: "patient_visible",
        is_medical: true,
        supported_languages: ["de"],
        text_block_keys: ["intro", "next_steps"],
      },
      {
        id: "single_order",
        label: "Einzelauftrag",
        description: "Einzelauftrag zum Rahmendienstleistungsvertrag.",
        art: "single_order",
        category: "contract",
        default_auto_name: "Einzelauftrag",
        default_status: "active",
        default_visibility: "internal",
        is_medical: false,
        supported_languages: ["de"],
        text_block_keys: [],
      },
      {
        id: "appointment_confirmation",
        label: "Terminbestätigung",
        description: "Formelle Terminbestätigung.",
        art: "appointment_confirmation",
        category: "clinic_correspondence",
        default_auto_name: "Terminbestätigung",
        default_status: "draft",
        default_visibility: "patient_visible",
        is_medical: false,
        supported_languages: ["de"],
        text_block_keys: [],
      },
    ],
    text_blocks: [
      {
        key: "intro",
        label: "Einleitung",
        description: "Kurze Einführung für den Patienten.",
      },
      {
        key: "next_steps",
        label: "Nächste Schritte",
        description: "Hinweise für die Nachbereitung.",
      },
    ],
  };

  const patientDetail = {
    id: patientId,
    patient_id: "PT-001",
    title: null,
    first_name: "Anna",
    last_name: "Muster",
    birth_date: "1990-01-01",
    gender: "diverse",
    nationality: "DE",
    residence_country: "DE",
    languages: ["de", "uk"],
    functional_labels: [],
    phone_primary: "+49 30 000000",
    phone_secondary: null,
    email: "anna@example.com",
    insurance_provider: "AOK",
    insurance_type: "public",
    insurance_number: "4711",
    is_active: true,
    created_at: "2026-01-01T09:00:00Z",
    updated_at: "2026-04-01T09:00:00Z",
    address_street: "Musterstrasse 1",
    address_city: "Berlin",
    address_zip: "10115",
    address_country: "DE",
    emergency_contact_name: "Max Muster",
    emergency_contact_phone: "+49 30 111111",
    emergency_contact_relation: "Spouse",
    legal_status: {
      dsgvo_signed: true,
      identity_verified: true,
      compliance_completed: true,
      contract_status: "signed",
      notes: null,
    },
    notes: "Portal-ready patient profile.",
  };
  const patientAssignments = [
    {
      user_id: userId,
      user_name: name,
      user_role: role,
      user_active: true,
      assigned_by_name: "System",
      assigned_at: "2026-01-01T09:00:00Z",
      revoked_at: null,
    },
  ];
  const patientContracts = [
    {
      id: "00000000-0000-0000-0000-000000000801",
      contract_number: "CTR-001",
      status: "signed",
      signed_at: "2026-03-01T09:00:00Z",
      valid_from: "2026-03-01",
      valid_to: "2026-12-31",
      created_at: "2026-03-01T09:00:00Z",
    },
  ];
  const patientInvoices = [
    {
      id: "00000000-0000-0000-0000-000000000601",
      invoice_number: "INV-001",
      invoice_type: "advance",
      status: "sent",
      issued_at: "2026-04-01",
      due_date: "2026-04-15",
      total_gross: "1000.00",
      paid_amount: "0.00",
      order_number: "ORD-001",
      quote_number: null,
    },
  ];
  const leads = [
    {
      id: "00000000-0000-0000-0000-000000000901",
      first_name: "Blocked",
      last_name: "Lead",
      email: "blocked.lead@example.com",
      phone: "+49 30 100001",
      source: "website_contact_form",
      country: "DE",
      intake_source: "website_contact",
      flow: "standard",
      lead_type: "form",
      console_promoted_at: null,
      qualification_status: "in_progress",
      compliance_status: "pending",
      conversion_ready: false,
      failed_outcome: { status: "none", reason: null, note: null, processed_at: null },
      submitted_at: "2026-04-01T09:00:00Z",
      created_at: "2026-04-01T09:00:00Z",
      attachment_count: 0,
    },
    {
      id: "00000000-0000-0000-0000-000000000902",
      first_name: "Ready",
      last_name: "Lead",
      email: "ready.lead@example.com",
      phone: "+49 30 100002",
      source: "Website Wizard",
      country: "DE",
      intake_source: "visitor_facade",
      flow: "medical",
      lead_type: "console",
      console_promoted_at: "2026-04-02T10:00:00Z",
      qualification_status: "in_progress",
      compliance_status: "signed",
      conversion_ready: true,
      failed_outcome: { status: "none", reason: null, note: null, processed_at: null },
      submitted_at: "2026-04-02T09:00:00Z",
      created_at: "2026-04-02T09:00:00Z",
      attachment_count: 0,
    },
  ];
  const leadDetails = new Map(
    leads.map((lead) => [
      lead.id,
      {
        ...lead,
        middle_name: lead.conversion_ready ? "Maria" : null,
        suffix: lead.conversion_ready ? "Jr." : null,
        date_of_birth: lead.conversion_ready ? "1990-01-01" : null,
        legal_sex: lead.conversion_ready ? "female" : null,
        primary_language: lead.conversion_ready ? "de" : "",
        locale: lead.conversion_ready ? "ru-RU" : "de",
        street_address: lead.conversion_ready ? "Hauptstr. 1" : null,
        city: lead.conversion_ready ? "Berlin" : null,
        state: lead.conversion_ready ? "Berlin" : null,
        zip_code: lead.conversion_ready ? "10115" : null,
        primary_phone_type: lead.conversion_ready ? "mobile" : null,
        phones: lead.conversion_ready
          ? [
              { number: "+49 30 100002", type: "mobile" },
              { number: "+49 30 100099", type: "work" },
            ]
          : [],
        whatsapp_number: lead.conversion_ready ? "+49 30 100002" : null,
        whatsapp_consent: lead.conversion_ready ? true : null,
        email_consent: lead.conversion_ready ? true : null,
        location: lead.conversion_ready ? "eu" : null,
        location_detailed: lead.conversion_ready ? "germany" : null,
        preferred_location: lead.conversion_ready ? "berlin" : null,
        visit_timing: lead.conversion_ready ? "within_4_weeks" : null,
        wants_membership: lead.conversion_ready ? false : null,
        selected_program: lead.conversion_ready ? "medical_treatment" : null,
        can_travel: lead.conversion_ready ? true : null,
        has_travel_documents: lead.conversion_ready ? true : null,
        currently_in_treatment: lead.conversion_ready ? true : null,
        has_health_risk_for_travel: lead.conversion_ready ? false : null,
        has_medical_records: lead.conversion_ready ? "yes" : null,
        records_in_accepted_language: lead.conversion_ready ? true : null,
        has_insurance: lead.conversion_ready ? true : null,
        insurance_covers_germany: lead.conversion_ready ? "not_sure" : null,
        needs_interpreter: lead.conversion_ready ? true : null,
        primary_concern_text: lead.conversion_ready ? "Orthopedic consultation" : null,
        additional_concerns: lead.conversion_ready ? "Initial medical history" : null,
        message: lead.conversion_ready
          ? "Please coordinate an orthopedic consultation and airport transfer."
          : null,
        services: lead.conversion_ready
          ? ["medical_treatment", "concierge_support"]
          : [],
        consent_automated_contact: lead.conversion_ready,
        consent_opt_out: lead.conversion_ready,
        consent_healthcare: lead.conversion_ready,
        consent_privacy_practices: lead.conversion_ready,
        notes: lead.conversion_ready
          ? "Ready for conversion."
          : "Needs compliance and identity completion.",
        attachments: [],
        converted_patient_id: null,
        converted_patient_pid: null,
        wizard_state: lead.id === "00000000-0000-0000-0000-000000000902"
          ? { step: "documents" }
          : {},
        readiness: {
          qualification_ready: true,
          conversion_ready: lead.conversion_ready,
          qualification_reasons: [],
          blocking_reasons: lead.conversion_ready
            ? []
            : [
                "Date of birth is missing",
                "Legal sex is missing",
                "Compliance status is not signed",
              ],
          checks: [
            {
              key: "contact",
              label: "Contact data complete",
              passed: true,
              blocking_for: "qualification",
            },
            {
              key: "compliance",
              label: "Compliance signed",
              passed: lead.conversion_ready,
              blocking_for: "convert",
            },
          ],
          steps: [
            { key: "master_data", label: "Stammdaten", ready: lead.conversion_ready },
            { key: "medical", label: "Medizinische Merkmale", ready: lead.conversion_ready },
            { key: "service", label: "Servicehistorie", ready: lead.conversion_ready },
            { key: "documents", label: "Unterlagen", ready: lead.conversion_ready },
            { key: "commercial", label: "Vertrag & Auftrag", ready: lead.conversion_ready },
            { key: "release", label: "Freigabe", ready: lead.conversion_ready },
          ],
        },
        lifecycle: {
          current_stage: "qualified",
          stage_entered_at: "2026-04-03T09:00:00Z",
          can_convert: lead.conversion_ready,
          can_resolve_failed: true,
          history: [
            {
              from_stage: "new",
              to_stage: "qualified",
              transition_kind: "qualify",
              note: null,
              metadata: {},
              changed_by: userId,
              created_at: "2026-04-03T09:00:00Z",
            },
          ],
        },
      },
    ]),
  );

  const buildDocument = (overrides: Record<string, unknown> = {}) => ({
    id: documentId,
    patient_id: patientId,
    order_id: null,
    appointment_id: "00000000-0000-0000-0000-000000000401",
    provider_context_ids: ["00000000-0000-0000-0000-000000000201"],
    has_active_patient_portal_user: true,
    patient_pid: "PT-001",
    patient_name: "Anna Muster",
    order_number: null,
    appointment_title: "Follow-up slot",
    auto_name: "MRI report",
    original_filename: "mri-report.pdf",
    art: "medical_report",
    category: "report",
    status: "active",
    visibility: portalShareActive ? "patient_visible" : "internal",
    is_medical: true,
    mime_type: "application/pdf",
    file_size: 2048,
    has_stored_file: true,
    klinik: "Clinic Cologne",
    ursprung: "provider",
    notes: null,
    uploaded_by_name: "Admin GMED",
    version_root_document_id: documentId,
    replaces_document_id: null,
    superseded_by_document_id: null,
    version_number: 1,
    version_count: 1,
    is_latest_version: true,
    file_deleted_at: null,
    file_deleted_by: null,
    file_deleted_by_name: null,
    file_delete_reason: null,
    created_at: "2026-04-01T09:00:00Z",
    updated_at: "2026-04-01T09:00:00Z",
    share_count: portalShareActive ? 1 : 0,
    shared_to_current: false,
    data_sensitivity: "medical",
    needs_categorization: false,
    classification_suggestion: null,
    ...overrides,
  });

  let documents = [
    buildDocument(),
    buildDocument({
      id: appointmentConfirmationId,
      auto_name: "Terminbestätigung",
      original_filename: "Terminbestätigung.pdf",
      art: "appointment_confirmation",
      category: "clinic_correspondence",
      status: "draft",
      visibility: "patient_visible",
      is_medical: false,
      klinik: null,
      ursprung: "template:appointment_confirmation",
      generated_template_id: "appointment_confirmation",
      data_sensitivity: "Patient Identity",
      version_root_document_id: appointmentConfirmationId,
      created_at: "2026-04-02T09:00:00Z",
      updated_at: "2026-04-02T09:00:00Z",
    }),
  ];
  let providerShares: Array<{
    id: string;
    shared_with_provider_id: string | null;
    shared_with_user_id: string | null;
    provider_name: string | null;
    target_user_name: string | null;
    target_user_role: string | null;
    shared_by_name: string | null;
    channel: string | null;
    message: string | null;
    requires_confirmation: boolean;
    confirmed: boolean;
    confirmed_at: string | null;
    shared_at: string;
    revoked_at: string | null;
  }> = [];
  let translationRequests: Array<{
    id: string;
    document_id: string;
    requested_language: string;
    status: string;
    note: string | null;
    requested_at: string;
    requested_by_name: string | null;
    assigned_to: string | null;
    assigned_to_name: string | null;
    assigned_at: string | null;
    source_language: string | null;
    source_text: string | null;
    translated_text: string | null;
    translated_at: string | null;
    translated_by_name: string | null;
    completed_at: string | null;
  }> = [];

  const buildPortalShares = () => [
    {
      id: "00000000-0000-0000-0000-000000000901",
      shared_with_provider_id: null,
      shared_with_user_id: null,
      provider_name: null,
      target_user_name: "Anna Muster",
      target_user_role: "patient",
      shared_by_name: "Admin GMED",
      channel: "patient_portal",
      message: null,
      requires_confirmation: true,
      confirmed: false,
      confirmed_at: null,
      shared_at: "2026-04-05T09:00:00Z",
      revoked_at: null,
    },
  ];

  function buildSharesForDocument(requestedDocumentId: string) {
    if (requestedDocumentId !== documentId) {
      return [];
    }

    return [
      ...(portalShareActive ? buildPortalShares() : []),
      ...providerShares,
    ];
  }

  function buildFeedbackSummary() {
    const total = feedbackRows.length;
    const reviewed = feedbackRows.filter((item) => item.status === "reviewed").length;
    const patientPortal = feedbackRows.filter((item) => item.source === "patient_portal").length;
    const staffCapture = feedbackRows.filter((item) => item.source === "staff_capture").length;
    const overallAverage =
      total === 0
        ? null
        : Number(
            (
              feedbackRows.reduce((sum, item) => sum + Number(item.overall_score || 0), 0) / total
            ).toFixed(1),
          );
    const promoters = feedbackRows.filter((item) => Number(item.nps_score) >= 9).length;
    const detractors = feedbackRows.filter((item) => Number(item.nps_score) <= 6).length;
    const passives = total - promoters - detractors;

    return {
      total_feedback: total,
      reviewed_feedback: reviewed,
      patient_portal_count: patientPortal,
      staff_capture_count: staffCapture,
      nps_score: total === 0 ? null : Math.round(((promoters - detractors) / total) * 100),
      promoters,
      passives,
      detractors,
      average_scores: {
        overall: overallAverage,
        interpreter: null,
        concierge: null,
        treatment: null,
        service: null,
        infrastructure: null,
        price_value: null,
      },
      top_promoters: [],
      interpreter_ranking: [],
      clinic_ranking: [],
    };
  }

  await page.route("**/auth/**", async (route) => {
    const url = new URL(route.request().url());
    const { pathname } = url;

    if (pathname === "/auth/login" && route.request().method() === "POST") {
      return json(route, {
        access_token: "playwright-access-token",
        refresh_token: "playwright-refresh-token",
        token_type: "Bearer",
        expires_in: 900,
      });
    }

    if (pathname === "/auth/logout") {
      return json(route, { ok: true });
    }

    return json(route, { message: "Not mocked" }, 404);
  });

  await page.route("**/api/v1/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.replace("/api/v1", "");

    if (path === "/me") {
      return json(route, {
        id: "00000000-0000-0000-0000-000000000001",
        email,
        name,
        role,
        created_at: "2026-01-01T00:00:00Z",
      });
    }

    if (path === "/stats/overview") {
      return json(route, {
        patients: 12,
        leads: 4,
        orders: 7,
        appointments: 5,
        cases: 3,
        users: 9,
      });
    }

    if (path === "/stats/leads") {
      return json(route, {
        total_this_month: 4,
        growth_pct: 12,
        qualified_this_month: 2,
        converted_this_month: 1,
        total_all: 19,
      });
    }

    if (path === "/stats/leads/monthly") {
      return json(route, [{ month: "2026-04", count: 4 }]);
    }

    if (path === "/stats/leads/by-status") {
      return json(route, [
        { status: "qualified", count: 2 },
        { status: "new", count: 1 },
      ]);
    }

    if (path === "/stats/orders/by-phase") {
      return json(route, [{ phase: "execution", count: 3 }]);
    }

    if (path === "/stats/appointments/upcoming") {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000101",
          title: "Follow-up slot",
          date: appointmentDate,
          time_start: "09:00",
          status: "planned",
          patient_name: "Patient One",
        },
      ]);
    }

    if (path === "/tasks") {
      return json(route, []);
    }

    if (path === "/notifications") {
      return json(route, []);
    }

    if (path === "/stats/ceo/dashboard") {
      return json(route, {
        summary: {
          invoiced_this_month: "1200.00",
          collected_this_month: "700.00",
          invoiced_this_quarter: "3000.00",
          outstanding_receivables: "500.00",
          average_revenue_per_patient: "250.00",
          on_time_payment_rate_pct: 91,
          new_patients_this_month: 3,
          active_patients_total: 12,
          active_patients_under_care: 7,
          returning_patients: 5,
          patients_with_orders: 6,
          retention_rate_pct: 83,
          retention_definition: "returning patients over patients with orders",
        },
        countries: [],
        service_mix: [],
        patient_manager_kpis: [],
        interpreter_kpis: [],
        concierge_kpis: [],
        provider_kpis: [],
      });
    }

    if (path === "/stats/forecasting") {
      return json(route, {
        allowed_sections: ["quote_pipeline", "collections", "followup", "clinic_capacity"],
        summary: { open_quotes: 1 },
        quote_pipeline: { by_status: [{ status: "sent", count: 1 }], gross_total: "1000.00" },
        collections: { payment_plan_count: 1 },
        followup: {
          milestones_due_next_30d: 1,
          package_end_due_next_30d: 1,
          followup_1w_due_next_30d: 0,
          followup_1m_due_next_30d: 0,
          followup_6m_due_next_30d: 0,
        },
        clinic_capacity: { clinics: [] },
      });
    }

    if (path === "/stats/risk-analysis") {
      return json(route, {
        allowed_sections: ["executive", "patient_manager", "billing"],
        executive: { total_alerts: 0, urgent_alerts: 0, high_alerts: 0, medium_alerts: 0 },
        patient_manager: {
          summary: {
            total_alerts: 0,
            urgent_alerts: 0,
            high_alerts: 0,
            medium_alerts: 0,
            complex_case_alerts: 0,
            overdue_appointments: 0,
            overdue_tasks: 0,
            overdue_checklists: 0,
          },
          alerts: [],
        },
        billing: {
          summary: {
            total_alerts: 0,
            urgent_alerts: 0,
            high_alerts: 0,
            medium_alerts: 0,
            overdue_invoice_count: 0,
            blocked_orders: 0,
            outstanding_balance_total: "0.00",
            exposure_gap_total: "0.00",
          },
          alerts: [],
        },
      });
    }

    if (path === "/feedback/summary") {
      return json(route, buildFeedbackSummary());
    }

    if (path === "/feedback") {
      return json(route, feedbackRows);
    }

    if (
      path.startsWith("/feedback/") &&
      path.endsWith("/review") &&
      route.request().method() === "POST"
    ) {
      const feedbackId = path.replace("/feedback/", "").replace("/review", "");
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        status?: string;
        review_note?: string | null;
      };
      let updatedRow: (typeof feedbackRows)[number] | null = null;
      feedbackRows = feedbackRows.map((item) => {
        if (item.id !== feedbackId) return item;
        updatedRow = {
          ...item,
          status: payload.status ?? "reviewed",
          review_note: payload.review_note ?? null,
          reviewed_by_name: "Admin GMED",
          reviewed_at: "2026-04-13T11:45:00Z",
        };
        return updatedRow;
      });
      return json(route, updatedRow ?? { message: "Not found" }, updatedRow ? 200 : 404);
    }

    if (path === "/providers/specializations") {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000211",
          code: "orthopedics",
          name_en: "Orthopedics",
          name_de: "Orthopädie",
          name_ru: "Ортопедия",
          is_active: true,
          sort_order: 10,
        },
        {
          id: "00000000-0000-0000-0000-000000000212",
          code: "cardiology",
          name_en: "Cardiology",
          name_de: "Kardiologie",
          name_ru: "Кардиология",
          is_active: true,
          sort_order: 20,
        },
      ]);
    }

    if (path === "/cases" && route.request().method() === "POST") {
      intakeCaseCreated = true;
      return json(route, { id: "00000000-0000-0000-0000-000000000971" }, 201);
    }

    if (path.startsWith("/cases?") && route.request().method() === "GET") {
      return json(route, intakeCaseCreated ? [{ id: "00000000-0000-0000-0000-000000000971" }] : []);
    }

    if (path === "/cases/00000000-0000-0000-0000-000000000971" && route.request().method() === "GET") {
      return json(route, {
        id: "00000000-0000-0000-0000-000000000971",
        case_id: "CASE-971",
        patient_id: "",
        manager_id: userId,
        status: "new",
        hauptanfragegrund: "Orthopädische Beratung",
        aktuelle_anamnese: "Beschwerden seit drei Wochen",
        zuweiser: null,
        notes: null,
        created_at: "2026-07-11T10:00:00Z",
        updated_at: "2026-07-11T10:00:00Z",
        vorerkrankungen: [],
        allergien: [],
        operationen: [],
        medikamente: [],
        pain_records: [],
        symptome: [],
      });
    }

    if (path === "/cases/00000000-0000-0000-0000-000000000971/anamnesis") {
      return json(route, { ok: true });
    }

    if (["vorerkrankungen", "allergien", "medikamente"].some((section) => path === `/cases/00000000-0000-0000-0000-000000000971/${section}`)) {
      return json(route, { ok: true });
    }

    if (path === "/cases/00000000-0000-0000-0000-000000000971/intake-completion") {
      return json(route, { ok: true, intake_completed_at: "2026-07-11T10:00:00Z" });
    }

    // A lead's clinical intake is saved to its prospect patient (patient_first lead model).
    const prospectPath = /^\/leads\/([^/]+)\/prospect$/.exec(path);
    if (prospectPath && route.request().method() === "POST") {
      const detail = leadDetails.get(prospectPath[1]);
      if (detail) {
        leadDetails.set(prospectPath[1], Object.assign({}, detail, {
          intake_model: "patient_first",
          prospect_patient_id: prospectPatientId,
          prospect_case_id: prospectCaseId,
        }));
      }
      return json(route, {
        patient_id: prospectPatientId,
        case_id: prospectCaseId,
        case_code: "CASE-971",
        lifecycle_status: "prospect",
        already_exists: false,
        attached: false,
      });
    }

    if (path.startsWith(`/patients/${prospectPatientId}/`)) {
      const section = path.replace(`/patients/${prospectPatientId}/`, "");
      if (section === "clinical") return json(route, prospectClinical);
      if (route.request().method() === "POST") {
        const payload = route.request().postDataJSON() as {
          kind?: "allergie" | "cave";
          items?: Array<Record<string, unknown>>;
        } & Record<string, unknown>;
        const withIds = (items: Array<Record<string, unknown>> = [], prefix: string) =>
          items.map((item, index) => ({ ...item, id: item.id ?? `${prefix}-${index + 1}` }));
        prospectClinical.revision += 1;
        if (section === "narrative") {
          prospectClinical.narrative = { ...payload, id: payload.id ?? "prospect-narrative-1", is_active: true, specializations: [] };
          return json(route, prospectClinical.narrative);
        }
        if (section === "diagnoses") prospectClinical.diagnoses = withIds(payload.items, "prospect-diagnosis");
        if (section === "medications") prospectClinical.medications = withIds(payload.items, "prospect-medication");
        if (section === "clinical-warnings" && payload.kind === "allergie") prospectClinical.allergien = withIds(payload.items, "prospect-allergy");
        if (section === "clinical-warnings" && payload.kind === "cave") prospectClinical.cave = withIds(payload.items, "prospect-cave");
        return json(route, { ok: true });
      }
    }

    if (path === "/providers" || path.startsWith("/providers?")) {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000201",
          name: "Clinic Cologne",
          provider_type: "medical",
          fachbereich: "Cardiology",
          is_active: true,
        },
      ]);
    }

    if (path.startsWith("/providers/") && path.endsWith("/doctors")) {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000202",
          name: "Doctor Cologne",
          fachbereich: "Cardiology",
        },
      ]);
    }

    if (path === "/doctors") {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000202",
          name: "Doctor Cologne",
          title: "Dr. med.",
          fachbereich: "Cardiology",
          provider_id: "00000000-0000-0000-0000-000000000201",
          provider_name: "Clinic Cologne",
        },
      ]);
    }

    if (path === "/patients" || path.startsWith("/patients?")) {
      return json(route, [
        {
          id: patientId,
          patient_id: "PT-001",
          first_name: "Anna",
          last_name: "Muster",
          birth_date: "1990-01-01",
          gender: "diverse",
          phone_primary: null,
          insurance_type: "public",
          is_active: true,
        },
      ]);
    }

    if (path === `/patients/${patientId}`) {
      return json(route, patientDetail);
    }

    if (path === `/patients/${patientId}/assignments`) {
      return json(route, patientAssignments);
    }

    if (path === `/patients/${patientId}/consent-choices`) {
      const emptyChoices = {
        agency_processing: true,
        doctors_to_agency: true,
        data_system: true,
        named_recipients: false,
        channel_email: false,
        channel_threema: false,
        channel_whatsapp: false,
        channel_telegram: false,
      };
      return json(route, {
        patient_id: patientId,
        version: "2026-11-16",
        max_recipients: 5,
        minor: false,
        can_edit: false,
        requested: null,
        effective: { choices: emptyChoices, recipients: [] },
        pending: { options: [], recipients: [] },
        history: [],
        documents: [],
        disclosure_text: "",
      });
    }

    if (path === `/patients/${patientId}/framework-contracts`) {
      return json(route, patientContracts);
    }

    if (path === `/patients/${patientId}/invoices`) {
      return json(route, patientInvoices);
    }

    if (path === `/patients/${patientId}/account-statement`) {
      return json(route, {
        patient_id: patientId,
        currency: "EUR",
        available_currencies: ["EUR"],
        scope: "staff",
        amounts_complete: true,
        summary: {
          invoiced_gross: "1000.00",
          cash_paid: "0.00",
          prepayment_applied: "0.00",
          available_prepayment: "0.00",
          invoice_due: "1000.00",
          external_receivable: "0.00",
          total_due: "1000.00",
          reconciliation_required: false,
          opening_balance: "0.00",
          debit_total: "1000.00",
          credit_total: "0.00",
          calculated_balance: "1000.00",
          closing_balance: "1000.00",
          balance_side: "debit",
          unreconciled_external_debit: "0.00",
        },
        redaction: {
          hidden_invoice_amount_count: 0,
          external_expense_count: 0,
          services_hidden: false,
        },
        movements: [],
        items: [],
      });
    }

    if (path === `/patients/${patientId}/financial-summary`) {
      return json(route, {
        patient_id: patientId,
        currency: "EUR",
        revenue_net: "1000.00",
        revenue_vat: "0.00",
        revenue_gross: "1000.00",
        paid_amount: "0.00",
        open_balance: "1000.00",
        overdue_amount: "0.00",
        expenses_net: null,
        expenses_vat: null,
        expenses_gross: null,
        margin_net: null,
        margin_percent: null,
        margin_visible: false,
        breakdown_by_order: [],
        breakdown_by_service_type: [],
        issues: [],
      });
    }

    if (path === `/patients/${patientId}/financial-ledger`) {
      return json(route, {
        patient_id: patientId,
        margin_visible: false,
        entries: [],
      });
    }

    if (path === `/patients/${patientId}/balance-adjustments`) {
      return json(route, { items: [] });
    }

    const loginEmailLead = path.match(/^\/leads\/([^/]+)\/portal-login-email$/)?.[1];
    if (loginEmailLead) {
      if (route.request().method() === "POST") {
        const body = route.request().postDataJSON() as { language: string };
        return json(route, {
          sent_to: leadDetails.get(loginEmailLead)?.email ?? "",
          // 15:42 in Berlin.
          sent_at: "2026-10-05T13:42:00Z",
          language: body.language,
          message_id: "email_01TEST",
          replayed: false,
        });
      }
      return json(route, {
        available: true,
        reason_code: "ready",
        can_send: true,
        lead_language: null,
        sent: [],
      });
    }

    if (path === "/leads" && route.request().method() === "POST") {
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        first_name?: string;
        last_name?: string;
        email?: string | null;
        phone?: string | null;
        source?: string | null;
        country?: string | null;
        notes?: string | null;
      };
      const createdId = "00000000-0000-0000-0000-000000000990";
      const createdAt = "2026-04-05T09:00:00Z";
      const listTemplate = leads[1];
      const detailTemplate = leadDetails.get(listTemplate.id);
      const createdLead = {
        ...listTemplate,
        id: createdId,
        first_name: payload.first_name ?? "",
        last_name: payload.last_name ?? "",
        email: payload.email ?? null,
        phone: payload.phone ?? null,
        source: payload.source ?? null,
        country: payload.country ?? null,
        intake_source: "manual",
        flow: null,
        lead_type: "console",
        console_promoted_at: null,
        qualification_status: "new",
        compliance_status: "pending",
        conversion_ready: false,
        submitted_at: null,
        created_at: createdAt,
      };
      leads.push(createdLead);
      if (detailTemplate) {
        leadDetails.set(createdId, {
          ...detailTemplate,
          ...createdLead,
          middle_name: null,
          suffix: null,
          date_of_birth: null,
          legal_sex: null,
          primary_language: "",
          locale: "de",
          street_address: null,
          city: null,
          state: null,
          zip_code: null,
          primary_concern_text: null,
          additional_concerns: null,
          requested_specialties: [],
          notes: payload.notes ?? null,
          wizard_state: {},
          ...(options.reusedParentProfile ? {
            street_address: "Inherited parent street 4", city: "Berlin", zip_code: "10115",
            citizenships: ["NL"],
          } : {}),
        });
      }
      return json(route, {
        id: createdId,
        portal_account: payload.email
          ? {
              user_id: "00000000-0000-0000-0000-000000000991",
              email: payload.email,
              created: !options.reusedParentProfile,
              reused: options.reusedParentProfile === true,
              one_time_password: options.reusedParentProfile ? null : "Kq7-mP2x-Rw9t",
            }
          : null,
      });
    }

    if (path === "/leads" || path.startsWith("/leads?")) {
      return json(route, leads);
    }

    if (path === "/agency-services" || path.startsWith("/agency-services?")) {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000951",
          service_key: "transport_coordination",
          service_name: "Transport coordination",
          description: "Transport and arrival coordination",
          unit_label: "case",
          unit_price: "12500.00",
          currency: "EUR",
          vat_rate: "19.00",
          is_active: true,
          valid_from: "2026-01-01", // a catalog price is only offered from its validity start
          valid_to: null,
          created_at: "2026-04-01T09:00:00Z",
          updated_at: "2026-04-01T09:00:00Z",
        },
      ]);
    }

    if (path.startsWith("/leads/")) {
      const leadSuffix = path.replace("/leads/", "");
      if (leadSuffix.endsWith("/promote-console") && route.request().method() === "POST") {
        const requestedId = leadSuffix.replace("/promote-console", "");
        const promotedAt = "2026-04-04T10:00:00Z";
        const listLead = leads.find((item) => item.id === requestedId);
        if (listLead) {
          listLead.lead_type = "console";
          listLead.console_promoted_at = promotedAt;
        }
        const detail = leadDetails.get(requestedId);
        if (detail) {
          leadDetails.set(requestedId, {
            ...detail,
            lead_type: "console",
            console_promoted_at: promotedAt,
          });
        }
        return json(route, { ok: true });
      }
      if (leadSuffix.endsWith("/failed-flow") && route.request().method() === "POST") {
        const requestedId = leadSuffix.replace("/failed-flow", "");
        const payload = JSON.parse(route.request().postData() ?? "{}") as {
          reason?: string;
          resolution?: string;
        };
        const failedOutcome = {
          status: "archived",
          reason: payload.reason ?? null,
          note: null,
          processed_at: "2026-04-04T11:00:00Z",
        };
        const listLead = leads.find((item) => item.id === requestedId);
        if (listLead) {
          listLead.qualification_status = "archived";
          listLead.failed_outcome = failedOutcome;
        }
        const detail = leadDetails.get(requestedId);
        if (detail) {
          leadDetails.set(requestedId, {
            ...detail,
            qualification_status: "archived",
            failed_outcome: failedOutcome,
          });
        }
        return json(route, { ok: true });
      }
      if (leadSuffix.endsWith("/qualify") && route.request().method() === "POST") {
        const requestedId = leadSuffix.replace("/qualify", "");
        const payload = JSON.parse(route.request().postData() ?? "{}") as {
          status?: string;
        };
        const qualificationStatus = payload.status ?? "in_progress";
        const listLead = leads.find((item) => item.id === requestedId);
        if (listLead) listLead.qualification_status = qualificationStatus;
        const detail = leadDetails.get(requestedId);
        if (detail) {
          leadDetails.set(requestedId, {
            ...detail,
            qualification_status: qualificationStatus,
          });
        }
        return json(route, { ok: true });
      }
      if (leadSuffix.endsWith("/update") && route.request().method() === "POST") {
        const requestedId = leadSuffix.replace("/update", "");
        const detail = leadDetails.get(requestedId);
        if (detail) {
          const payload = JSON.parse(route.request().postData() ?? "{}") as Record<
            string,
            unknown
          >;
          leadDetails.set(requestedId, { ...detail, ...payload });
        }
        return json(route, { ok: true });
      }
      if (!leadSuffix.includes("/")) {
        const detail = leadDetails.get(leadSuffix);
        if (detail) {
          return json(route, detail);
        }
      }
    }

    if (path === "/appointments/meta/staff") {
      return json(route, []);
    }

    if (path === "/appointments" || path.startsWith("/appointments?")) {
      return json(route, [
        {
          id: "00000000-0000-0000-0000-000000000401",
          title: "Follow-up slot",
          date: appointmentDate,
          time_start: "09:00",
          time_end: "10:00",
          type: "medical",
          status: "planned",
          location: "Clinic Cologne",
          interpreter_response: "accepted",
          checklist_phase: "coordination",
          patient_id: "00000000-0000-0000-0000-000000000301",
          patient_name: "Anna Muster",
          patient_pid: "PT-001",
          provider_id: "00000000-0000-0000-0000-000000000201",
          provider_name: "Clinic Cologne",
          doctor_id: "00000000-0000-0000-0000-000000000202",
          doctor_name: "Doctor Cologne",
          owner_user_id: "00000000-0000-0000-0000-000000000001",
          owner_name: "Admin GMED",
          owner_role: "ceo",
          interpreter_id: null,
          interpreter_name: null,
          recurrence_series_id: null,
          recurrence_frequency: null,
          recurrence_interval: null,
          recurrence_count: null,
          recurrence_until: null,
          recurrence_index: 1,
          recurrence_series_size: 1,
          is_blocked: false,
        },
      ]);
    }

    if (
      path === "/appointments/meta/attention" ||
      path.startsWith("/appointments/meta/attention?")
    ) {
      return json(route, []);
    }

    if (path === "/documents/meta/staff") {
      return json(route, [
        { id: userId, name, role },
        { id: translatorId, name: translatorName, role: "patient_manager" },
      ]);
    }

    if (path === "/documents/meta/categories") {
      return json(route, {
        categories: [{ key: "report", label: "Report" }],
        arts: ["medical_report"],
      });
    }

    if (path === "/documents/templates") {
      return json(route, templateCatalog);
    }

    if (path === "/documents" || path.startsWith("/documents?")) {
      return json(route, documents);
    }

    if (path === "/documents/generate" && route.request().method() === "POST") {
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        template_id?: string;
        patient_id?: string | null;
        auto_name?: string | null;
        status?: string;
        visibility?: string;
        language?: string | null;
      };
      generatedDocumentPayloads.push(payload as Record<string, unknown>);
      const template = templateCatalog.templates.find(
        (item) => item.id === payload.template_id,
      );
      const generatedId = `00000000-0000-0000-0000-0000000005${10 + nextGeneratedDocumentIndex}`;
      const generatedName =
        payload.auto_name?.trim() || template?.default_auto_name || "Generated document";
      const generatedDocument = buildDocument({
        id: generatedId,
        auto_name: generatedName,
        original_filename: `${generatedName}.pdf`,
        art: template?.art ?? "generated_document",
        category: template?.category ?? "generated",
        status: payload.status ?? template?.default_status ?? "active",
        visibility:
          payload.visibility ?? template?.default_visibility ?? "patient_visible",
        mime_type: "application/pdf",
        file_size: 4096,
        uploaded_by_name: "Admin GMED",
        version_root_document_id: generatedId,
        version_number: 1,
        version_count: 1,
        patient_id: payload.patient_id ?? "00000000-0000-0000-0000-000000000301",
        created_at: `2026-04-1${nextGeneratedDocumentIndex}T10:00:00Z`,
        updated_at: `2026-04-1${nextGeneratedDocumentIndex}T10:00:00Z`,
        share_count: 0,
      });
      nextGeneratedDocumentIndex += 1;
      documents = [generatedDocument, ...documents];
      return json(route, {
        id: generatedId,
        auto_name: generatedName,
        original_filename: `${generatedName}.pdf`,
        mime_type: "application/pdf",
        file_size: 4096,
        language: payload.language ?? "de",
        version_number: 1,
        preview_html: `<html><body><h1>${generatedName}</h1><p>Template preview</p></body></html>`,
      });
    }

    if (path.startsWith("/documents/") && path.endsWith("/download")) {
      const requestedDocumentId = path
        .replace("/documents/", "")
        .replace("/download", "");
      const requestedDocument = documents.find((item) => item.id === requestedDocumentId);
      if (!requestedDocument) {
        return json(route, { message: "Not found" }, 404);
      }
      return route.fulfill({
        status: 200,
        contentType: requestedDocument.mime_type ?? "application/pdf",
        body: `%PDF-1.4
1 0 obj
<< /Type /Catalog >>
endobj
%%EOF`,
      });
    }

    const requestedDocument = documents.find((item) => path === `/documents/${item.id}`);
    if (requestedDocument) {
      return json(route, requestedDocument);
    }

    if (
      path === `/documents/${documentId}/delete` &&
      route.request().method() === "POST"
    ) {
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        reason?: string | null;
      };
      const updatedDocument = buildDocument({
        ...documents.find((item) => item.id === documentId),
        has_stored_file: false,
        status: "archived",
        file_deleted_at: "2026-04-13T12:30:00Z",
        file_deleted_by: "00000000-0000-0000-0000-000000000001",
        file_deleted_by_name: "Admin GMED",
        file_delete_reason: payload.reason ?? null,
        visibility: "internal",
        share_count: 0,
      });
      documents = documents.map((item) =>
        item.id === documentId ? updatedDocument : item,
      );
      portalShareActive = false;
      providerShares = [];
      return json(route, {
        ok: true,
        document: updatedDocument,
      });
    }

    if (
      path === `/documents/${documentId}/shares` &&
      route.request().method() === "POST"
    ) {
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        shared_with_provider_id?: string | null;
        channel?: string | null;
        message?: string | null;
        requires_confirmation?: boolean;
      };
      const createdShare = {
        id: `00000000-0000-0000-0000-0000000009${20 + nextProviderShareIndex}`,
        shared_with_provider_id:
          payload.shared_with_provider_id ?? "00000000-0000-0000-0000-000000000201",
        shared_with_user_id: null,
        provider_name: "Clinic Cologne",
        target_user_name: null,
        target_user_role: null,
        shared_by_name: "Admin GMED",
        channel: payload.channel ?? "email",
        message: payload.message ?? null,
        requires_confirmation: payload.requires_confirmation ?? true,
        confirmed: false,
        confirmed_at: null,
        shared_at: `2026-04-0${5 + nextProviderShareIndex}T09:00:00Z`,
        revoked_at: null,
      };
      nextProviderShareIndex += 1;
      providerShares = [createdShare, ...providerShares];
      return json(route, { ok: true });
    }

    if (
      path.startsWith(`/documents/${documentId}/shares/`) &&
      path.endsWith("/revoke") &&
      route.request().method() === "POST"
    ) {
      const shareId = path
        .replace(`/documents/${documentId}/shares/`, "")
        .replace("/revoke", "");
      providerShares = providerShares.map((share) =>
        share.id === shareId
          ? {
              ...share,
              revoked_at: "2026-04-12T09:00:00Z",
            }
          : share,
      );
      return json(route, { ok: true });
    }

    if (path.startsWith("/documents/") && path.endsWith("/shares")) {
      const requestedId = path.replace("/documents/", "").replace("/shares", "");
      return json(route, buildSharesForDocument(requestedId));
    }

    if (path.startsWith("/documents/") && path.endsWith("/versions")) {
      const requestedId = path.replace("/documents/", "").replace("/versions", "");
      const requested = documents.find((item) => item.id === requestedId);
      return json(route, requested ? [requested] : []);
    }

    if (
      path.startsWith("/documents/") &&
      path.endsWith("/translation-requests") &&
      route.request().method() === "POST"
    ) {
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        requested_language?: string;
        note?: string | null;
      };
      const createdRequest = {
        id: `00000000-0000-0000-0000-0000000011${10 + nextTranslationRequestIndex}`,
        document_id: path
          .replace("/documents/", "")
          .replace("/translation-requests", ""),
        requested_language: payload.requested_language ?? "de",
        status: "pending",
        note: payload.note ?? null,
        requested_at: `2026-04-1${nextTranslationRequestIndex}T09:00:00Z`,
        requested_by_name: "Admin GMED",
        assigned_to: null,
        assigned_to_name: null,
        assigned_at: null,
        source_language: null,
        source_text: null,
        translated_text: null,
        translated_at: null,
        translated_by_name: null,
        completed_at: null,
      };
      nextTranslationRequestIndex += 1;
      translationRequests = [createdRequest, ...translationRequests];
      return json(route, createdRequest);
    }

    if (path.startsWith("/documents/") && path.endsWith("/translation-requests")) {
      const requestedId = path
        .replace("/documents/", "")
        .replace("/translation-requests", "");
      return json(
        route,
        translationRequests.filter((item) => item.document_id === requestedId),
      );
    }

    if (
      path.startsWith("/documents/translation-requests/") &&
      path.endsWith("/update") &&
      route.request().method() === "POST"
    ) {
      const requestId = path
        .replace("/documents/translation-requests/", "")
        .replace("/update", "");
      const payload = JSON.parse(route.request().postData() ?? "{}") as {
        status?: string;
        note?: string | null;
        source_language?: string | null;
        source_text?: string | null;
        translated_text?: string | null;
        assigned_to?: string | null;
      };
      let updatedRequest: (typeof translationRequests)[number] | null = null;
      translationRequests = translationRequests.map((item) => {
        if (item.id !== requestId) return item;
        const assignedTo =
          payload.assigned_to === undefined
            ? item.assigned_to
            : payload.assigned_to;
        updatedRequest = {
          ...item,
          status: payload.status ?? item.status,
          note: payload.note ?? item.note,
          assigned_to: assignedTo,
          assigned_to_name:
            assignedTo === userId
              ? name
              : assignedTo === translatorId
                ? translatorName
                : null,
          assigned_at:
            payload.assigned_to === undefined
              ? item.assigned_at
              : assignedTo
                ? "2026-04-13T10:05:00Z"
                : null,
          source_language:
            payload.source_language !== undefined
              ? payload.source_language
              : item.source_language,
          source_text:
            payload.source_text !== undefined
              ? payload.source_text
              : item.source_text,
          translated_text:
            payload.translated_text !== undefined
              ? payload.translated_text
              : item.translated_text,
          translated_at:
            payload.source_text !== undefined ||
            payload.translated_text !== undefined ||
            payload.source_language !== undefined
              ? "2026-04-13T10:15:00Z"
              : item.translated_at,
          translated_by_name:
            payload.source_text !== undefined ||
            payload.translated_text !== undefined ||
            payload.source_language !== undefined
              ? "Admin GMED"
              : item.translated_by_name,
          completed_at:
            (payload.status ?? item.status) === "completed"
              ? "2026-04-13T10:30:00Z"
              : item.completed_at,
        };
        return updatedRequest;
      });
      return json(route, updatedRequest ?? { message: "Not found" }, updatedRequest ? 200 : 404);
    }

    if (path.startsWith("/documents/") && path.endsWith("/text-extraction")) {
      const requestedId = path
        .replace("/documents/", "")
        .replace("/text-extraction", "");
      return json(route, {
        status: "available",
        method: "pdf_text",
        message: null,
        extracted_text:
          requestedId === appointmentConfirmationId
            ? "hiermit bestätigen wir, dass Frau MUSTER, Anna, geb. am 01.01.1990, Reisepass Nr.: MA1234567, gültig bis 01.01.2050, sämtliche Termine hat."
            : "MRI report text",
        has_text: true,
        extracted_at: "2026-04-05T09:00:00Z",
        extracted_by: "00000000-0000-0000-0000-000000000001",
        extracted_by_name: "Admin GMED",
      });
    }

    if (
      path === `/documents/${documentId}/portal-release` &&
      route.request().method() === "POST"
    ) {
      portalShareActive = true;
      return json(route, { ok: true });
    }

    if (
      path === `/documents/${documentId}/portal-release/revoke` &&
      route.request().method() === "POST"
    ) {
      portalShareActive = false;
      return json(route, { ok: true });
    }

    if (path === "/documents/intake-queue") {
      return json(route, []);
    }

    if (path === "/orders" || path.startsWith("/orders?")) {
      return json(route, []);
    }

    if (path === "/quotes" || path.startsWith("/quotes?")) {
      return json(route, []);
    }

    if (path === "/invoices" || path.startsWith("/invoices?")) {
      return json(route, {
        items: [
          {
            id: "00000000-0000-0000-0000-000000000601",
            quote_id: null,
            quote_number: null,
            order_id: "00000000-0000-0000-0000-000000000701",
            order_number: "ORD-001",
            contract_id: null,
            patient_id: "00000000-0000-0000-0000-000000000301",
            patient_name: "Anna Muster",
            patient_pid: "PT-001",
            invoice_number: "INV-001",
            invoice_type: "advance",
            status: "sent",
            issued_at: "2026-04-01",
            due_date: "2026-04-15",
            total_net: "1000.00",
            total_vat: "0.00",
            total_gross: "1000.00",
            paid_amount: "0.00",
            balance_due: "1000.00",
            paid_at: null,
            notes: null,
            created_at: "2026-04-01T09:00:00Z",
            updated_at: "2026-04-01T09:00:00Z",
            line_items: [],
          },
        ],
        page: 1,
        per_page: 25,
        total: 1,
        total_pages: 1,
      });
    }

    return json(route, []);
  });
}

test.describe("staff smoke flows", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      window.localStorage.setItem("gmed_lang", "de");
    });
    await installStaffApiMocks(page);
    await loginAsStaff(page, "admin@gmed.de");
    await expect(page.getByRole("link", { name: /Dashboard/i })).toBeVisible();
  });

  test("converted patient documents show DEMO signatures for all package members and the bundle", async ({ page }) => {
    const patientId = "00000000-0000-0000-0000-000000000301";
    const documents = Array.from({ length: 7 }, (_, index) => ({
      id: `00000000-0000-4000-8000-00000000100${index}`,
      filename: `DEMO document ${index + 1}.pdf`, auto_name: `DEMO document ${index + 1}`,
      patient_id: patientId, status: "active", category: "consent", is_medical: false,
      created_at: "2026-10-15T09:00:00Z", mime_type: "application/pdf", signed_at: null,
    }));
    const bundleId = documents[6].id;
    await page.route(`**/api/v1/patients/${patientId}/documents`, route => json(route, documents));
    await page.route("**/api/v1/document-signatures/statuses?*", route => json(route, documents.map(doc => ({
      document_id: doc.id, status: "completed", test_mode: true, result_document_id: bundleId,
    }))));
    await page.goto(`/patients/${patientId}?tab=documents`);
    // The table also renders a phone card list (hidden from `sm` up) with the same
    // chips since 19ede1ad5 (2026-12-08): the desktop assertions read the table.
    const table = page.getByRole("table");
    for (const doc of documents) {
      await expect(table.getByTestId(`document-demo-signature-${doc.id}`)).toHaveText("DEMO · Unterzeichnet");
      await expect(page.locator(`[data-document-signature-id="${doc.id}"]:visible`)).toHaveAttribute("data-signature-status", "completed");
    }
    const statusCell = table.getByTestId(`document-demo-signature-${documents[0].id}`).locator('xpath=ancestor::*[@role="cell"]');
    await statusCell.scrollIntoViewIfNeeded();
    const statusMargins = await statusCell.evaluate(cell => {
      const bounds = cell.getBoundingClientRect();
      // The status badge and the DEMO chip side by side (the cell wraps them in an outer span).
      const chip = cell.querySelector("[data-testid^=\"document-demo-signature-\"]");
      return [...(chip?.parentElement?.children ?? [])].map(badge => {
        const rect = badge.getBoundingClientRect();
        return [rect.top - bounds.top, bounds.bottom - rect.bottom, rect.left - bounds.left, bounds.right - rect.right];
      });
    });
    expect(statusMargins).toHaveLength(2);
    for (const margins of statusMargins) {
      for (const margin of margins) expect(margin).toBeGreaterThanOrEqual(0);
    }
    await page.screenshot({ path: "test-results/design-qa/patient-demo-documents.png" });
  });

  test("navigation categories persist and reveal the active route", async ({ page }) => {
    const nav = page.locator(".app-navigation");
    const category = nav.getByRole("button", { name: "CRM", exact: true });
    const leads = nav.locator('a[href="/leads"]');
    await expect(category).toHaveAttribute("aria-expanded", "true");
    await category.press("Enter");
    await expect(category).toHaveAttribute("aria-expanded", "false");
    await expect(leads).toBeHidden();
    await page.reload();
    await expect(category).toHaveAttribute("aria-expanded", "false");
    await expect(leads).toBeHidden();
    await page.goto("/leads");
    await expect(category).toHaveAttribute("aria-expanded", "true");
    await expect(leads).toBeVisible();
    await category.click();
    await expect(leads).toBeHidden();
    await category.press("Space");
    await expect(leads).toBeVisible();
  });

  test("staff can open dashboard, patients, appointments, documents and invoices", async ({
    page,
  }) => {
    await expect(page).toHaveURL(/\/$/);
    await expect(page.getByText("Admin GMED", { exact: true })).toBeVisible();

    await page.goto("/patients");
    await expect(page).toHaveURL(/\/patients$/);
    await expect(page.getByRole("table").getByText("Anna Muster")).toBeVisible();

    await page.goto("/appointments");
    await expect(page).toHaveURL(/\/appointments$/);
    await expect(page.getByText("Follow-up slot")).toBeVisible();

    await page.goto("/documents");
    await expect(page).toHaveURL(/\/documents$/);
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page.goto("/invoices");
    await expect(page).toHaveURL(/\/invoices$/);
    await expect(page.getByRole("table").getByText("INV-001")).toBeVisible();
  });

  test("staff can release and revoke a document from patient portal scope", async ({
    page,
  }) => {
    await page.goto("/documents");
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page.getByRole("table").getByText("MRI report").click();
    await expect(
      page.getByRole("button", {
        name: /Ins Patientenportal freigeben/i,
      }),
    ).toBeVisible();

    await page
      .getByRole("button", {
        name: /Ins Patientenportal freigeben/i,
      })
      .click();
    // "1 aktive Portalfreigabe" — counted in the right form since QA 2026-10-12 B2-02.
    await expect(page.getByText(/aktive Portalfreigabe/i)).toBeVisible();

    await expect(
      page.getByRole("button", {
        name: /Portalfreigabe widerrufen/i,
      }),
    ).toBeEnabled();

    await page
      .getByRole("button", {
        name: /Portalfreigabe widerrufen/i,
      })
      .click();
    await expect(
      page.getByText(/Noch keine aktiven Portal-Freigaben|No active portal releases/i),
    ).toBeVisible();
  });

  test("staff can generate a document from template", async ({ page }) => {
    await page.goto("/documents");
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page
      .getByRole("button", { name: /Aus Vorlage generieren/i })
      .click();

    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();

    await chooseComboboxOption(
      page,
      dialog.getByRole("combobox", { name: /Vorlage/i }),
      /Treatment plan|Behandlungsplan/i,
    );
    await chooseComboboxOption(
      page,
      dialog.getByRole("combobox", { name: /^Patient\s*\*?$/ }),
      /Anna Muster/i,
    );
    await dialog.getByLabel("Dateiname").first().fill("Behandlungsplan April");

    await dialog.locator("form").evaluate((formElement) => {
      (formElement as HTMLFormElement).requestSubmit();
    });

    await expect(
      page
        .locator('[role="status"]')
        .filter({ hasText: /Version 1 erzeugt/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("heading", { name: "Behandlungsplan April" }),
    ).toBeVisible();
  });

  test("staff sends typed bindings when generating a single order", async ({
    page,
  }) => {
    // A single order is always generated for one of the patient's orders (3cffe0f2).
    const orderId = "00000000-0000-0000-0000-000000000711";
    await page.route("**/api/v1/orders?patient_id=00000000-0000-0000-0000-000000000301", (route) =>
      json(route, [{
        id: orderId, order_number: "A-BIND-ORDER", patient_id: "00000000-0000-0000-0000-000000000301",
        patient_name: "Anna Muster", patient_pid: "PT-001", phase: "intake", status: "active",
      }]),
    );
    await page.goto("/documents");

    await page
      .getByRole("button", { name: /Aus Vorlage generieren/i })
      .click();

    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();

    await chooseComboboxOption(
      page,
      dialog.getByRole("combobox", { name: /Vorlage/i }),
      /Einzelauftrag/i,
    );
    await chooseComboboxOption(
      page,
      // The single-order template also has a "Patient Land" combobox.
      dialog.getByRole("combobox", { name: /^Patient\s*\*?$/ }),
      /Anna Muster/i,
    );
    await chooseComboboxOption(
      page,
      dialog.getByRole("combobox", { name: /^Aufträge?\s*\*?$/ }),
      /A-BIND-ORDER/,
    );

    await dialog.getByLabel("Dateiname").first().fill("Einzelauftrag Mai");
    await dialog.getByLabel("Laufende Nr. des Einzelauftrags").fill("5");
    await dialog.getByLabel("Patient E-Mail").fill("anna.binding@example.test");
    await dialog.getByLabel("Auftragsnummer").fill("EA-BIND-5");
    await dialog.getByLabel("Zahler/in Anrede").fill("Frau");
    await dialog.getByLabel("Zahler/in (Name)").fill("Erika Zahlerin");
    await dialog
      .getByLabel("Bestandteile / Rangfolge")
      .fill("Anlage A: Vorbefunde und Medikationsliste");

    await dialog.locator("form").evaluate((formElement) => {
      (formElement as HTMLFormElement).requestSubmit();
    });

    await expect(
      page
        .locator('[role="status"]')
        .filter({ hasText: /Version 1 erzeugt/i }),
    ).toBeVisible();

    expect(generatedDocumentPayloads.at(-1)).toMatchObject({
      template_id: "single_order",
      auto_name: "Einzelauftrag Mai",
      patient_id: "00000000-0000-0000-0000-000000000301",
      order_id: orderId,
      bindings: {
        order_sequence: 5,
        party_email: "anna.binding@example.test",
        order_number: "EA-BIND-5",
        payer_salutation: "Frau",
        payer_name: "Erika Zahlerin",
        order_components: "Anlage A: Vorbefunde und Medikationsliste",
      },
    });
  });

  test("staff sees passport bindings when editing a Terminbestätigung version", async ({
    page,
  }) => {
    await page.goto("/documents");
    const appointmentConfirmationRow = page
      .getByText("Terminbestätigung", { exact: true })
      .first();
    await expect(appointmentConfirmationRow).toBeVisible();

    await appointmentConfirmationRow.click();
    const detail = page.getByRole("main");
    await expect(
      page.getByRole("heading", { name: "Terminbestätigung", level: 1, exact: true }),
    ).toBeVisible();

    await detail.getByRole("button", { name: /Neue Version/i }).click();
    const dialog = page.getByRole("dialog", { name: "Neue Version", exact: true });
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveAccessibleDescription("Terminbestätigung");
    await expect(dialog.getByLabel("Reisepass-Nr.")).toHaveValue("MA1234567");
    // Date bindings use the segmented date picker, whose day/month/year fields sit next to the label.
    const passportValidUntil = dialog.getByText("Reisepass gültig bis", { exact: true }).locator("..");
    await expect(passportValidUntil.getByRole("spinbutton", { name: pickerSection.day })).toHaveText("01");
    await expect(passportValidUntil.getByRole("spinbutton", { name: pickerSection.month })).toHaveText("01");
    await expect(passportValidUntil.getByRole("spinbutton", { name: pickerSection.year })).toHaveText("2050");

    await dialog.locator("form").evaluate((formElement) => {
      (formElement as HTMLFormElement).requestSubmit();
    });

    expect(generatedDocumentPayloads.at(-1)).toMatchObject({
      template_id: "appointment_confirmation",
      replace_document_id: "00000000-0000-0000-0000-000000000502",
      bindings: {
        passport_number: "MA1234567",
        passport_valid_until: "2050-01-01",
      },
    });
  });

  test("staff can share a document with provider and revoke it with cover message", async ({
    page,
  }) => {
    await page.goto("/documents");
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page.getByRole("table").getByText("MRI report").click();
    const sheet = page.getByRole("main");
    await expect(
      page.getByRole("heading", { name: "MRI report", level: 1, exact: true }),
    ).toBeVisible();

    await sheet.getByRole("button", { name: /Freigabe erstellen/i }).click();
    const shareSheet = page.locator('[data-slot="sheet-content"]').filter({
      has: page.getByRole("heading", { name: /Freigabe erstellen|Create share/i }),
    });
    await expect(shareSheet).toBeVisible();
    const shareForm = shareSheet.locator("form").last();
    const providerToggle = shareForm.getByRole("button", { name: /^Provider$/i });
    await providerToggle.scrollIntoViewIfNeeded();
    await providerToggle.click();
    await chooseComboboxOption(
      page,
      shareForm.getByRole("combobox", { name: /Provider auswählen/i }),
      /Clinic Cologne/i,
    );
    await shareForm
      .getByPlaceholder(/Kurzer Kontext/i)
      .fill("Bitte fuer das Kardiologie-Team freigeben.");
    await shareForm
      .getByRole("button", { name: /Freigabe erstellen/i })
      .click();

    await expect(sheet.getByText(/Provider.*Clinic Cologne/)).toBeVisible();
    await expect(
      sheet.getByText("Bitte fuer das Kardiologie-Team freigeben."),
    ).toBeVisible();

    await sheet.getByRole("button", { name: /^Widerrufen$/i }).click();

    await expect(
      sheet.getByText(/^Widerrufen$|^Revoked$/i).first(),
    ).toBeVisible();
  });

  test("staff can delete a stored document file and keep metadata trail", async ({
    page,
  }) => {
    await page.goto("/documents");
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page.getByRole("table").getByText("MRI report").click();
    const sheet = page.getByRole("main");
    await expect(
      page.getByRole("heading", { name: "MRI report", level: 1, exact: true }),
    ).toBeVisible();

    await sheet.getByRole("button", { name: /Datei/i }).click();
    const deleteDialog = page.getByRole("dialog", { name: "Datei löschen", exact: true });
    await expect(deleteDialog).toBeVisible();
    await expect(deleteDialog).toContainText("Die Datei wird unwiderruflich gelöscht.");
    await deleteDialog
      .getByPlaceholder(/Warum wird die gespeicherte Datei entfernt/i)
      .fill("Patient requested binary removal after handoff.");
    await deleteDialog
      .locator("button")
      .filter({ hasText: "endg" })
      .click();

    await expect(sheet.getByText(/Gespeicherte Datei entfernt/i)).toBeVisible();
    await expect(sheet.getByText("Patient requested binary removal after handoff.")).toBeVisible();
    await expect(sheet.getByRole("button", { name: /Herunterladen/i })).toBeDisabled();
  });

  test("staff can create and complete a document translation workspace flow", async ({
    page,
  }) => {
    await page.goto("/documents");
    await expect(page.getByRole("table").getByText("MRI report")).toBeVisible();

    await page.getByRole("table").getByText("MRI report").click();
    const sheet = page.getByRole("main");
    await expect(
      page.getByRole("heading", { name: "MRI report", level: 1, exact: true }),
    ).toBeVisible();
    await expect(
      sheet.getByRole("heading", { name: /bersetzungsanfragen/i }),
    ).toBeVisible();

    await sheet.locator("button").filter({ hasText: "bersetzung anfordern" }).click();
    const translationSheet = page.locator('[data-slot="sheet-content"]').filter({
      hasText: /bersetzung anfordern|Request translation/i,
    });
    await expect(translationSheet).toBeVisible();
    await chooseComboboxOption(page, translationSheet.getByRole("combobox").first(), /Deutsch|German/i);
    await translationSheet
      .getByPlaceholder(/Umfang, Frist oder Lieferhinweise/i)
      .first()
      .fill("Patient-safe English version for portal handoff.");
    await translationSheet
      .locator("button")
      .filter({ hasText: "bersetzung anfordern" })
      .click();

    await expect(
      sheet.locator("p").filter({ hasText: /^Admin GMED$/ }),
    ).toBeVisible();
    await sheet.getByText(/Zugewiesen: Nicht zugewiesen|Assigned: Unassigned/i).click();

    await sheet.locator("button").filter({ hasText: "Extrahierten Text" }).click();
    await sheet.getByLabel(/Ausgangstext/i).fill("Original German report");
    await sheet.getByLabel(/bersetzter Text/i).fill("Patient-safe English report");
    await sheet
      .getByLabel(/Notizen|Notes/i)
      .fill("Ready for patient delivery.");
    const assigneeSaveRequest = page.waitForRequest((request) => {
      if (
        request.method() !== "POST" ||
        !request.url().includes("/api/v1/documents/translation-requests/") ||
        !request.url().endsWith("/update")
      ) {
        return false;
      }
      const payload = JSON.parse(request.postData() ?? "{}") as {
        assigned_to?: string | null;
        status?: string;
      };
      return (
        payload.status === "in_progress" &&
        payload.assigned_to === "00000000-0000-0000-0000-000000000002"
      );
    });
    await Promise.all([
      assigneeSaveRequest,
      chooseComboboxOption(
        page,
        sheet.getByRole("combobox", { name: /Zuständig/i }),
        /Uliana Mu/i,
      ),
    ]);
    const workspaceSaveRequest = page.waitForRequest((request) => {
      if (
        request.method() !== "POST" ||
        !request.url().includes("/api/v1/documents/translation-requests/") ||
        !request.url().endsWith("/update")
      ) {
        return false;
      }
      const payload = JSON.parse(request.postData() ?? "{}") as {
        status?: string;
        source_text?: string | null;
        translated_text?: string | null;
        note?: string | null;
        assigned_to?: string | null;
      };
      return (
        payload.status === "in_progress" &&
        payload.source_text === "Original German report" &&
        payload.translated_text === "Patient-safe English report" &&
        payload.note === "Ready for patient delivery." &&
        !Object.prototype.hasOwnProperty.call(payload, "assigned_to")
      );
    });
    await Promise.all([
      workspaceSaveRequest,
      sheet.getByRole("button", { name: /Workspace speichern/i }).click(),
    ]);

    await expect(
      sheet.getByLabel(/bersetzter Text/i),
    ).toHaveValue("Patient-safe English report");

    await page.reload();
    const reloadedSheet = page.getByRole("main");
    await expect(
      page.getByRole("heading", { name: "MRI report", level: 1, exact: true }),
    ).toBeVisible();
    await reloadedSheet
      .getByText(/Zugewiesen: Uliana Mu|Assigned: Uliana Mu/i)
      .click();
    await expect(reloadedSheet.getByLabel(/Ausgangstext/i)).toHaveValue(
      "Original German report",
    );
    await expect(reloadedSheet.getByLabel(/bersetzter Text/i)).toHaveValue(
      "Patient-safe English report",
    );
    await expect(reloadedSheet.getByLabel(/Notizen|Notes/i)).toHaveValue(
      "Ready for patient delivery.",
    );
    await expect(
      reloadedSheet.getByText(/Zugewiesen: Uliana Mu|Assigned: Uliana Mu/i),
    ).toBeVisible();

    await sheet.getByRole("button", { name: /Aktionen|Actions/i }).click();
    await page
      .locator("[data-translation-action-menu]")
      .last()
      .locator("button")
      .filter({ hasText: "Abschlie" })
      .first()
      .click();
    await expect(sheet.getByText(/Abgeschlossen|Completed/i).first()).toBeVisible();
    await expect(sheet.getByText("Ready for patient delivery.")).toBeVisible();
  });

  test("staff can review portal feedback from the feedback workspace", async ({
    page,
  }) => {
    await page.goto("/feedback");
    await expect(page).toHaveURL(/\/feedback$/);
    await expect(
      page.getByRole("heading", { name: /Feedback und NPS|Feedback and NPS/i }),
    ).toBeVisible();

    const feedbackCard = page
      .getByRole("row")
      .filter({ hasText: "Anna Muster" })
      .first();
    await expect(feedbackCard).toBeVisible();
    await expect(feedbackCard.getByText(/Eingereicht|Submitted/i)).toBeVisible();

    await feedbackCard.click();

    const reviewSheet = page.getByRole("dialog").filter({
      hasText: "Portal feedback from Anna.",
    });
    await expect(
      reviewSheet.getByRole("heading", {
        name: /Feedback|Review/i,
      }).first(),
    ).toBeVisible();
    await reviewSheet
      .getByPlaceholder(
        /Operative Nachverfolgung oder Pr|Operational follow-up or review note/i,
      )
      .fill("Reviewed with the clinic manager and added to the quality follow-up list.");
    await reviewSheet
      .getByRole("button", {
        name: /fung speichern|Save review/i,
      })
      .click();

    await expect(reviewSheet).toHaveCount(0);
    await expect(
      feedbackCard.getByText(/^Gepr|^Reviewed$/i).first(),
    ).toBeVisible();
  });
});

// Orders are no longer created inline from the patient page: since 8758abc2 the repeat intake
// ("Erneute Anfrage") is the single patient entry to the order wizard. That flow is covered by
// repeat-intake.spec.ts and "repeat examination is the single patient entry to the order wizard".
test.describe("patient orders", () => {
  const patientId = "00000000-0000-0000-0000-000000000301";
  test.beforeEach(async ({page}) => {
    await page.addInitScript(() => localStorage.setItem("gmed_lang", "de"));
    await installStaffApiMocks(page);
    await loginAsStaff(page, "admin@gmed.de");
  });

  test("opens the global orders list from a patient sheet on the first click", async ({page}) => {
    await page.setViewportSize({width:1100, height:900});
    const requests: string[] = [];
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    await page.route(/\/api\/v1\/orders(?:\?.*)?$/, async route => {
      const url = new URL(route.request().url());
      requests.push(url.search);
      await pending;
      return json(route, url.searchParams.get("patient_id") === patientId ? [{
        id:"patient-linked-order", order_number:"A-PATIENT-FIRST-001", patient_id:patientId,
        patient_name:"Anna Muster", patient_pid:"PT-001", phase:"discovery", status:"active",
        total_estimated:"100", total_actual:"100", currency:"EUR", created_at:"2026-09-07T09:00:00Z",
      }] : []);
    });
    try {
      await page.goto(`/patients?patient=${patientId}`);
      const sheet = page.getByRole("dialog");
      await sheet.getByRole("button", {name:"Aufträge", exact:true}).click();
      await expect(page).toHaveURL(new RegExp(`/orders\\?patient=${patientId}$`));
      await expect.poll(() => requests.length).toBeGreaterThan(0);
    } finally {
      release();
    }
    await expect(page.getByRole("row").filter({hasText:"A-PATIENT-FIRST-001"})).toBeVisible();
    expect(requests.every(query => new URLSearchParams(query).get("patient_id") === patientId)).toBe(true);
  });

  test("patient orders tab sorts the complete list before pagination", async ({page}) => {
    const orders = Array.from({length:60}, (_, index) => ({id:`order-${index}`, order_number:`A-${String(index + 1).padStart(3, "0")}`, phase:"discovery", status:"active", created_at:"2026-09-07T09:00:00Z"}));
    await page.route(`**/api/v1/patients/${patientId}/orders`, route => json(route, orders));
    await page.goto(`/patients/${patientId}?tab=orders`);
    const header = page.getByRole("columnheader").filter({hasText:/^Auftrag/});
    await header.click();
    await header.click();
    await expect(page.getByRole("row").filter({hasText:"A-060"})).toBeVisible();
    await expect(page.getByRole("row").filter({hasText:"A-001"})).toHaveCount(0);
  });
});

test.describe("patient-profile RBAC shell", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      window.localStorage.setItem("gmed_lang", "de");
    });
    await installStaffApiMocks(page, {
      role: "ceo_assistant",
      email: "assistant@gmed.de",
      name: "CEO Assistant",
      userId: "00000000-0000-0000-0000-000000000002",
    });
    await loginAsStaff(page, "assistant@gmed.de");
    await expect(page.getByText("CEO Assistant", { exact: true }).first()).toBeVisible();
  });

  // Owner decision 2026-10-11: the CEO assistant reads everything, the patient's
  // documents and medical record included, and writes nothing.
  test("ceo assistant reads the patient's documents and commercial tabs read-only", async ({
    page,
  }) => {
    // The shared mock answers unknown paths with `[]`; the workflow tab needs the checklist shape.
    await page.route("**/api/v1/patients/00000000-0000-0000-0000-000000000301/workflow-checklist", route => json(route, {
      scope_type: "patient", scope_id: "00000000-0000-0000-0000-000000000301", open_count: 0, completed_count: 0, items: [],
    }));
    await page.goto("/patients/00000000-0000-0000-0000-000000000301?tab=documents");
    const workspaceNav = page.getByRole("complementary");

    await expect(page.getByRole("heading", { name: "Anna Muster" })).toBeVisible();
    await expect(page.getByRole("status").getByText("Nur Ansicht", { exact: true })).toBeVisible();
    // The documents tab stays open; the assistant creates and uploads nothing.
    await expect(page).toHaveURL(/\/patients\/00000000-0000-0000-0000-000000000301\?tab=documents$/);
    await expect(workspaceNav.getByRole("link", { name: "Dokumente", exact: true })).toBeVisible();
    const documentsTab = page.getByRole("tabpanel");
    await expect(documentsTab.getByRole("button", { name: "Spalten", exact: false })).toBeVisible();
    for (const action of ["Dokument erstellen", "Aus Vorlage generieren", "Dokument hochladen"]) {
      await expect(documentsTab.getByRole("button", { name: action, exact: true })).toHaveCount(0);
    }
    // Filtering is reading: the filters stay usable in the read-only view.
    await expect(documentsTab.getByRole("combobox", { name: "Status", exact: true })).toBeEnabled();
    await expect(documentsTab.getByRole("combobox", { name: "Typ", exact: true })).toBeEnabled();
    await expect(
      workspaceNav.getByRole("link", { name: "Diagnosen & Medikation", exact: true }),
    ).toBeVisible();
    await expect(
      workspaceNav.getByRole("link", { name: /Relations/i }),
    ).toHaveCount(0);
    await expect(
      workspaceNav.getByRole("link", { name: /Timeline/i }),
    ).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: /Open documents/i }),
    ).toHaveCount(0);

    // Since 01e54c7f8 (2026-11-29) the menu has two hubs with sub-tabs: relations,
    // curators, workflow and timeline under «Kontakte, Team & Verlauf»; invoices,
    // billing, period overview and contracts under «Finanzen & Verträge».
    const teamHub = workspaceNav.getByRole("link", { name: "Kontakte, Team & Verlauf", exact: true });
    const financeHub = workspaceNav.getByRole("link", { name: "Finanzen & Verträge", exact: true });
    await expect(teamHub).toBeVisible();
    await expect(financeHub).toBeVisible();

    // The assistant reads every tab, the workflow too (owner rule "reads
    // everything", QA 2026-10-12 B2-06).
    await teamHub.click();
    await expect(page).toHaveURL(/tab=relations/);
    const teamTabs = page.getByRole("tablist", { name: "Kontakte, Team & Verlauf", exact: true });
    await teamTabs.getByRole("tab", { name: "Arbeitsablauf", exact: true }).click();
    await expect(page).toHaveURL(/tab=workflow/);
    await expect(teamTabs.getByRole("tab", { name: "Arbeitsablauf", exact: true })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("tabpanel")).toBeVisible();

    await financeHub.click();
    await expect(page).toHaveURL(/tab=invoices/);
    await expect(page.getByText("INV-001").first()).toBeVisible();

    await page.getByRole("tablist", { name: "Finanzen & Verträge", exact: true })
      .getByRole("tab", { name: "Verträge & Pakete", exact: true }).click();
    await expect(page).toHaveURL(/tab=contracts/);
    await expect(page.getByText("CTR-001").first()).toBeVisible();
  });

  test("a malformed account statement does not crash the patient workspace", async ({
    page,
  }) => {
    await page.route(
      "**/api/v1/patients/00000000-0000-0000-0000-000000000301/account-statement",
      (route) => json(route, []),
    );

    await page.goto("/patients/00000000-0000-0000-0000-000000000301");

    await expect(page.getByRole("heading", { name: "Anna Muster" })).toBeVisible();
    await expect(
      page.getByText(/Seite konnte nicht geladen werden|Page could not be loaded/i),
    ).toHaveCount(0);
  });
});

test.describe("lead wizard UX", () => {
  test.setTimeout(30_000);
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      window.localStorage.setItem("gmed_lang", "de");
    });
    await installStaffApiMocks(page);
    await loginAsStaff(page, "admin@gmed.de");
  });

  for (const width of [390, 1440]) {
    test(`prepayment deadline saves local time without editing received cash at ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: 960 });
      const leadId = "00000000-0000-0000-0000-000000000901";
      const orderId = "00000000-0000-0000-0000-000000000968";
      let deadline: string | null = "2026-09-10T10:00:00Z";
      let required = true;
      const writes: Record<string, unknown>[] = [];
      const order = () => ({
        id: orderId, order_number: "A-DEADLINE-TEST", patient_id: null, lead_id: leadId,
        phase: "discovery", status: "active", total_estimated: "100", currency: "EUR",
        signed_patient: true, signed_agency: true, prepayment_required: required,
        prepayment_amount: "100", prepayment_due_at: deadline,
        date_from: "2026-09-10", date_to: "2026-09-17", leistungen: [],
        payment_tracking: { status: "awaiting_invoice", required_amount: "100", received_amount: "0", remaining_amount: "100", currency: "EUR", due_at: deadline },
      });
      await page.route("**/api/v1/orders?*", (route) => json(route, [order()]));
      await page.route(`**/api/v1/orders/${orderId}`, (route) => json(route, order()));
      await page.route(`**/api/v1/orders/${orderId}/commercial-basis`, (route) => {
        const payload = route.request().postDataJSON();
        writes.push(payload);
        if ("prepayment_due_at" in payload) deadline = payload.prepayment_due_at || null;
        if ("prepayment_required" in payload) required = payload.prepayment_required;
        if (!required) deadline = null;
        return json(route, { ok: true, order_id: orderId, ...order() });
      });
      await page.goto(`/leads?lead=${leadId}&view=wizard`);
      const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
      await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
      const field = wizard.getByText("Vorauszahlung fällig bis", { exact: true }).locator("xpath=ancestor::label[1]");
      const input = wizard.locator("#lead-wizard-prepayment-deadline");
      await expect(field).toBeVisible();
      await field.getByRole("spinbutton", { name: pickerSection.day }).fill("12");
      await field.getByRole("spinbutton", { name: pickerSection.hours }).fill("15");
      await field.getByRole("spinbutton", { name: pickerSection.minutes }).fill("30");
      await field.getByRole("spinbutton", { name: pickerSection.minutes }).press("Tab");
      // The app keeps every time in Europe/Berlin, whatever the browser time zone:
      // 12.09.2026 15:30 in Berlin (CEST, UTC+2) is 13:30 UTC.
      const expected = "2026-09-12T13:30:00.000Z";
      await expect.poll(() => deadline).toBe(expected);
      await expect(input).toHaveValue("12.09.2026 15:30");
      await expect(wizard.getByText("Rechnung ausstehend", { exact: true })).toBeVisible();
      // Received cash is recorded on the patient's invoices: the wizard has no such field
      // any more (6bb759e4), and the deadline write carries no amount.
      await expect(wizard.getByRole("textbox", { name: "Erhaltene Vorauszahlung", exact: true })).toHaveCount(0);
      expect(writes.every((payload) => !("paid_amount" in payload))).toBe(true);
      await field.scrollIntoViewIfNeeded();
      await page.screenshot({ path: test.info().outputPath(`prepayment-deadline-${width}.png`) });
      const day = field.getByRole("spinbutton", { name: pickerSection.day });
      await day.click();
      await day.press("ControlOrMeta+A");
      await page.keyboard.press("Backspace");
      await page.keyboard.press("Tab");
      await expect.poll(() => deadline).toBeNull();
    });
  }

  test("estimated outlays are persisted without VAT and included in the estimate payload", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const contractId = "00000000-0000-0000-0000-000000000971";
    const orderId = "00000000-0000-0000-0000-000000000972";
    const quoteId = "00000000-0000-0000-0000-000000000973";
    const serviceId = "00000000-0000-0000-0000-000000000974";
    let nextLineId = 975;
    let quote: Record<string, unknown> | null = null;
    const serviceWrites: Record<string, unknown>[] = [];
    const persistedLines: Record<string, unknown>[] = [{
      id: serviceId,
      client_reference: `lead-wizard:${leadId}:coordination`,
      description: "Coordination",
      quantity: "1",
      unit_price: "100",
      unit_price_snapshot: "100",
      currency: "EUR",
      currency_snapshot: "EUR",
      vat_rate: "19",
      vat_rate_snapshot: "19",
      is_cost_passthrough: false,
      status: "planned",
    }];
    const order = () => ({
      id: orderId,
      order_number: "A-OUTLAYS-TEST",
      source_lead_id: leadId,
      contract_id: contractId,
      phase: "discovery",
      status: "active",
      total_estimated: quote?.total_gross ?? "119",
      currency: "EUR",
      signed_patient: false,
      signed_agency: false,
      prepayment_required: false,
      leistungen: persistedLines,
    });

    await page.route(`**/api/v1/framework-contracts?lead_id=${leadId}`, (route) =>
      json(route, [{ id: contractId, status: "sent", valid_from: "2026-09-01" }]),
    );
    await page.route(`**/api/v1/orders?lead_id=${leadId}`, (route) => json(route, [order()]));
    await page.route(`**/api/v1/orders/${orderId}`, (route) => json(route, order()));
    await page.route(`**/api/v1/orders/${orderId}/commercial-basis`, (route) =>
      json(route, { ok: true, order_id: orderId }),
    );
    await page.route(`**/api/v1/orders/${orderId}/leistungen`, (route) => {
      const payload = route.request().postDataJSON() as Record<string, unknown>;
      serviceWrites.push(payload);
      const existing = persistedLines.findIndex(
        (line) => line.client_reference === payload.client_reference,
      );
      const saved = {
        id: existing >= 0
          ? persistedLines[existing]?.id
          : `00000000-0000-0000-0000-000000000${nextLineId++}`,
        ...payload,
        unit_price_snapshot: String(payload.unit_price ?? "0"),
        currency: "EUR",
        currency_snapshot: "EUR",
        vat_rate_snapshot: String(payload.vat_rate ?? "0"),
        status: "planned",
      };
      if (existing >= 0) persistedLines[existing] = saved;
      else persistedLines.push(saved);
      return json(route, { id: saved.id }, 201);
    });
    await page.route(`**/api/v1/orders/${orderId}/leistungen/sync-lead-wizard`, (route) =>
      json(route, { ok: true, removed_count: 0 }),
    );
    await page.route(`**/api/v1/orders/${orderId}/quotes`, (route) => {
      const lineItems = persistedLines
        .toSorted((left, right) => Number(left.is_cost_passthrough) - Number(right.is_cost_passthrough))
        .map((line) => {
          const quantity = Number(line.quantity);
          const unitPrice = Number(line.unit_price_snapshot);
          const passthrough = line.is_cost_passthrough === true;
          const vatRate = passthrough ? 0 : Number(line.vat_rate_snapshot);
          const lineNet = quantity * unitPrice;
          const lineVat = lineNet * vatRate / 100;
          return {
            description: line.description,
            quantity: String(quantity),
            unit_price: unitPrice.toFixed(2),
            vat_rate: vatRate.toFixed(2),
            is_cost_passthrough: passthrough,
            line_net: lineNet.toFixed(2),
            line_vat: lineVat.toFixed(2),
            line_gross: (lineNet + lineVat).toFixed(2),
          };
        });
      const totalNet = lineItems.reduce((sum, line) => sum + Number(line.line_net), 0);
      const totalVat = lineItems.reduce((sum, line) => sum + Number(line.line_vat), 0);
      quote = {
        id: quoteId,
        order_id: orderId,
        order_number: "A-OUTLAYS-TEST",
        contract_id: contractId,
        patient_id: null,
        lead_id: leadId,
        patient_name: "Ready Lead",
        patient_pid: "",
        quote_number: "KV-OUTLAYS-TEST",
        status: "draft",
        total_net: totalNet.toFixed(2),
        total_vat: totalVat.toFixed(2),
        total_gross: (totalNet + totalVat).toFixed(2),
        valid_until: null,
        paid_amount: "0",
        paid_at: null,
        notes: null,
        version_count: 1,
        current_version_number: 1,
        created_at: "2026-09-14T18:00:00Z",
        updated_at: "2026-09-14T18:00:00Z",
        line_items: lineItems,
      };
      return json(route, quote, 201);
    });
    await page.route("**/api/v1/quotes?*", (route) => json(route, quote ? [quote] : []));

    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await wizard.getByRole("button", { name: "Voraussichtliche Auslagen hinzufügen" }).click();
    await wizard.getByRole("textbox", { name: "Voraussichtliche Auslagen", exact: true }).fill("50");
    await wizard.getByRole("button", { name: "Kostenvoranschlag erstellen" }).click();

    await expect.poll(() => serviceWrites.find(
      (payload) => payload.description === "Voraussichtliche Auslagen",
    )).toMatchObject({
      description: "Voraussichtliche Auslagen",
      quantity: 1,
      unit_price: 50,
      vat_rate: 0,
      is_cost_passthrough: true,
    });
    // The estimate is created after the service writes: wait for it (the check ran too early).
    await expect.poll(() => (quote?.line_items as Record<string, unknown>[] | undefined)?.at(-1)).toMatchObject({
      description: "Voraussichtliche Auslagen",
      line_gross: "50.00",
    });
    expect(quote?.total_gross).toBe("169.00");

    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const generatedRequest = page.waitForRequest((request) =>
      request.method() === "POST"
      && request.url().endsWith("/documents/generate")
      && request.postDataJSON().template_id === "order_cost_estimate",
    );
    await wizard
      .locator("#lead-wizard-order-cost-estimate-document")
      .getByRole("button", { name: "Erstellen", exact: true })
      .click();
    const documentPayload = (await generatedRequest).postDataJSON();
    expect(documentPayload.bindings.service_lines.map(
      (line: { description: string }) => line.description,
    )).toEqual(["Coordination", "Voraussichtliche Auslagen"]);
    expect(documentPayload.bindings.service_lines.at(-1)).toMatchObject({
      description: "Voraussichtliche Auslagen",
      quantity: "1",
      // German money with the euro sign, as on the document (owner rule "1.234,56 €").
      fee: "50,00 €",
      line_total: "50,00 €",
      vat_rate: "0",
    });
    expect(documentPayload.bindings.estimate_total).toBe("169,00 €");
  });

  test("catalog placeholders follow lead selections through the generated order request", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const contractId = "00000000-0000-0000-0000-000000000981";
    const orderId = "00000000-0000-0000-0000-000000000982";
    const template = "Individuelle Beratung bei den Fachärzten für [Fachrichtung 1], [Fachrichtung 2], [Fachrichtung 3], [Fachrichtung n], und [Fachrichtung n+1] im Zeitraum [Datum Beginn] bis [Datum Ende].";
    const descriptionItems = [
      { id: "consultation", text: template },
      { id: "administration", text: "Administrative Unterstützung;\nWeitere Leistungen;" },
    ];
    const order = {
      id: orderId, source_lead_id: leadId, contract_id: contractId,
      order_number: "A-BINDING-TEST", prepayment_required: false,
      leistungen: [{
        id: "00000000-0000-0000-0000-000000000983", description: "Beratung",
        agency_service_id: "00000000-0000-0000-0000-000000000951",
        agency_service_description_items_snapshot: descriptionItems,
        agency_service_description: "Changed catalog wording must not replace the saved scope.",
        quantity: "1", unit_price: "100", vat_rate: "19",
      }],
    };
    await page.route(`**/api/v1/framework-contracts?lead_id=${leadId}`, (route) => json(route, [{ id: contractId, status: "sent" }]));
    await page.route(`**/api/v1/framework-contracts/${contractId}/status`, (route) => json(route, { id: contractId }));
    await page.route(`**/api/v1/orders?lead_id=${leadId}`, (route) => json(route, [order]));
    await page.route(`**/api/v1/orders/${orderId}`, (route) => json(route, order));
    await page.route(`**/api/v1/orders/${orderId}/commercial-basis`, (route) => json(route, { ok: true }));
    await page.route(`**/api/v1/orders/${orderId}/leistungen`, (route) => json(route, { id: order.leistungen[0].id }));
    await page.route(`**/api/v1/orders/${orderId}/leistungen/sync-lead-wizard`, (route) => json(route, { ok: true }));
    await page.route(`**/api/v1/orders/${orderId}/quotes`, (route) => json(route, { id: "00000000-0000-0000-0000-000000000984" }));
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="request"]').dispatchEvent("click");
    await chooseComboboxOption(page, wizard.getByRole("combobox", { name: "Fachrichtung hinzufügen" }), "Orthopädie");
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await setDatePickerValue(wizard.locator("#lead-wizard-program-date-from"), "2026-09-10");
    await setDatePickerValue(wizard.locator("#lead-wizard-program-date-to"), "2026-09-17");
    const first = "Individuelle Beratung bei den Fachärzten für Orthopädie im Zeitraum 10.09.2026 bis 17.09.2026.";
    await expect(wizard.getByRole("table").getByTitle(`${first}\n\n${descriptionItems[1].text}`, { exact: true })).toBeVisible();

    await wizard.locator('[data-step="request"]').dispatchEvent("click");
    await chooseComboboxOption(page, wizard.getByRole("combobox", { name: "Fachrichtung hinzufügen" }), "Kardiologie");
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await setDatePickerValue(wizard.locator("#lead-wizard-program-date-to"), "2026-09-21");
    const changed = "Individuelle Beratung bei den Fachärzten für Orthopädie und Kardiologie im Zeitraum 10.09.2026 bis 21.09.2026.";
    await expect(wizard.getByRole("table").getByTitle(`${changed}\n\n${descriptionItems[1].text}`, { exact: true })).toBeVisible();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const generatedRequest = page.waitForRequest((request) => request.url().endsWith("/documents/generate") && request.method() === "POST");
    await wizard.locator("#lead-wizard-order-document").getByRole("button", { name: "Erstellen", exact: true }).click();
    const request = await generatedRequest;
    expect(request.postDataJSON()).toMatchObject({
      template_id: "single_order", lead_id: leadId, order_id: orderId,
      bindings: {
        specialties: "Orthopädie, Kardiologie", period_from: "2026-09-10", period_to: "2026-09-21",
        service_lines: [{
          description: "Beratung", note: `${changed}\n\n${descriptionItems[1].text}`,
          description_items: [{ id: "consultation", text: changed }, descriptionItems[1]],
        }],
      },
    });
    expect((await request.response())?.ok()).toBe(true);
    expect(descriptionItems[0].text).toBe(template);
  });

  test("document preview retries failed actions and confirms the displayed signature", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const documentId = "00000000-0000-0000-0000-000000000978";
    let signed = false;
    let signAttempts = 0;
    let failNextDownload = false;
    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [{
      id: documentId,
      lead_id: leadId,
      auto_name: "Consent",
      original_filename: "consent-v2.pdf",
      document_number: "DOC-1001-V02",
      generated_template_id: "privacy_consents",
      mime_type: "application/pdf",
      file_size: 2048,
      created_at: "2026-09-05T10:00:00Z",
      has_stored_file: true,
      is_latest_version: true,
      signed_at: signed ? "2026-09-05T11:00:00Z" : null,
      compliance_kind: signed ? "dsgvo" : null,
    }]));
    await page.route(`**/api/v1/documents/${documentId}/download`, (route) => {
      if (failNextDownload) {
        failNextDownload = false;
        return json(route, { error: "Download temporarily unavailable" }, 503);
      }
      return route.fulfill({ status: 200, contentType: "application/pdf", body: previewPdf });
    });
    // Owner decision 2026-10-11: a generated consent is signed only with the
    // scan of the signed copy, never by one click (no mark-signed request).
    let oneClickAttempts = 0;
    await page.route(`**/api/v1/documents/${documentId}/mark-signed`, (route) => {
      oneClickAttempts += 1;
      return json(route, { error: "signature_evidence_required" }, 409);
    });
    await page.route(`**/api/v1/documents/${documentId}/paper-signature`, (route) => {
      signAttempts += 1;
      if (signAttempts === 1) return json(route, { error: "Confirmation temporarily unavailable" }, 503);
      signed = true;
      return json(route, { ok: true, document_id: documentId, replaced_document_id: documentId, signed_at: "2026-09-05T11:00:00Z" });
    });
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await wizard.getByRole("button", { name: "consent-v2.pdf", exact: true }).click();
    const preview = page.getByRole("dialog", { name: "consent-v2.pdf", exact: true });
    await expect(preview).toBeVisible();
    await expect(preview.getByText("Version 2", { exact: true })).toBeVisible();
    // PDFs render through pdf.js (d3556d2b) instead of a blob iframe.
    await expect(preview.getByRole("img", { name: "PDF, Seite 1" })).toBeVisible();

    failNextDownload = true;
    await preview.getByRole("button", { name: "Datei herunterladen", exact: true }).click();
    await expect(preview.getByRole("alert")).toContainText("Serverfehler. Bitte erneut versuchen");
    const downloadPromise = page.waitForEvent("download");
    await preview.getByRole("button", { name: "Datei herunterladen", exact: true }).click();
    expect((await downloadPromise).suggestedFilename()).toBe("consent-v2.pdf");
    await expect(preview.getByRole("alert")).toHaveCount(0);

    await preview.getByRole("button", { name: "Unterschrift bestätigen", exact: true }).click();
    const paper = page.getByRole("dialog", { name: "Unterschrift bestätigen", exact: true });
    await expect(paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true })).toBeDisabled();
    await paper.locator('input[type="file"]').setInputFiles({ name: "consent-signed.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4 signed") });
    await paper.getByRole("checkbox").check();
    await paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true }).click();
    await expect(paper.getByRole("alert")).toBeVisible();
    await paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true }).click();
    await expect(paper).toBeHidden();
    expect(signAttempts).toBe(2);
    expect(oneClickAttempts).toBe(0);
    // The scan is a new version of the document: the preview closes and the list shows it signed.
    await expect(preview).toBeHidden();
    await expect(wizard.getByText("Unterzeichnet", { exact: true }).first()).toBeVisible();
  });

  test("framework signature needs the signed scan and updates the contract chip without reopening the wizard", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const documentId = "00000000-0000-0000-0000-000000000977";
    const contractId = "00000000-0000-0000-0000-000000000976";
    const orderId = "00000000-0000-0000-0000-000000000975";
    let signed = false;
    const order = {
      id: orderId,
      source_lead_id: leadId,
      contract_id: contractId,
      order_number: "A-20260905-0001",
      prepayment_required: false,
      leistungen: [{ id: "service-1", description: "Transfer", quantity: "1", unit_price: "100", vat_rate: "19" }],
    };
    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [{
      id: documentId, lead_id: leadId, auto_name: "Framework contract",
      original_filename: "framework.pdf", generated_template_id: "framework_contract",
      mime_type: "application/pdf", file_size: 2048, has_stored_file: true, is_latest_version: true,
      created_at: "2026-09-05T10:00:00Z",
      signed_at: signed ? "2026-09-05T11:00:00Z" : null,
      compliance_kind: signed ? "framework_contract" : null,
    }]));
    await page.route(`**/api/v1/framework-contracts?lead_id=${leadId}`, (route) => json(route, [{
      id: contractId, status: signed ? "signed" : "sent",
    }]));
    await page.route(`**/api/v1/framework-contracts/${contractId}/status`, (route) => json(route, { id: contractId }));
    await page.route(`**/api/v1/orders?lead_id=${leadId}`, (route) => json(route, [order]));
    await page.route(`**/api/v1/orders/${orderId}`, (route) => json(route, order));
    await page.route(`**/api/v1/orders/${orderId}/commercial-basis`, (route) => json(route, { ok: true }));
    await page.route(`**/api/v1/orders/${orderId}/leistungen`, (route) => json(route, { id: "service-1" }));
    await page.route(`**/api/v1/orders/${orderId}/leistungen/sync-lead-wizard`, (route) => json(route, { ok: true }));
    let downloads = 0;
    await page.route(`**/api/v1/documents/${documentId}/download`, (route) => {
      downloads += 1;
      return route.fulfill({ status: 200, contentType: "application/pdf", body: previewPdf });
    });
    // Owner decision 2026-10-11: the scan of the paper copy signs the contract
    // on the server; the wizard sets no status and marks nothing by one click.
    let statusOrMarkRequests = 0;
    await page.route(`**/api/v1/documents/${documentId}/mark-signed`, (route) => {
      statusOrMarkRequests += 1;
      return json(route, { error: "signature_evidence_required" }, 409);
    });
    await page.route(`**/api/v1/documents/${documentId}/paper-signature`, (route) => {
      signed = true;
      return json(route, { ok: true, document_id: documentId, replaced_document_id: documentId, signed_at: "2026-09-05T11:00:00Z" });
    });
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const frameworkRow = wizard.locator("#lead-wizard-framework-document");
    await expect(frameworkRow.getByRole("heading", { name: "Rahmenvertrag", exact: true })).toBeVisible();
    await expect(frameworkRow.getByText("Erstellt", { exact: true })).toBeVisible();
    await wizard.getByRole("button", { name: "framework.pdf", exact: true }).click();
    const preview = page.getByRole("dialog", { name: "framework.pdf", exact: true });
    await expect(preview.getByRole("img", { name: "PDF, Seite 1" })).toBeVisible();
    expect(downloads).toBeGreaterThan(0);
    await preview.getByRole("button", { name: "Unterschrift bestätigen", exact: true }).click();
    const paper = page.getByRole("dialog", { name: "Unterschrift bestätigen", exact: true });
    await paper.locator('input[type="file"]').setInputFiles({ name: "framework-signed.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4 signed") });
    await paper.getByRole("checkbox").check();
    await paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true }).click();
    await expect(paper).toBeHidden();
    await expect(preview).toBeHidden();
    // QA 2026-10-11 C-07: the contract chip follows the signature without "Aktualisieren".
    await expect(frameworkRow.getByText("Unterzeichnet", { exact: true })).toBeVisible();
    expect(statusOrMarkRequests).toBe(0);
  });

  test("the enhanced check and the patient form need the signed scan instead of one click", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const eddId = "00000000-0000-0000-0000-000000000981";
    const formId = "00000000-0000-0000-0000-000000000982";
    const signed = new Set<string>();
    const generated = (id: string, template: string, filename: string, kind: string | null) => ({
      id, lead_id: leadId, auto_name: filename, original_filename: filename,
      generated_template_id: template, mime_type: "application/pdf", file_size: 2048,
      created_at: "2026-09-05T10:00:00Z", has_stored_file: true, is_latest_version: true,
      signed_at: signed.has(id) ? "2026-09-05T11:00:00Z" : null,
      // A paper-signed patient form records no compliance kind.
      compliance_kind: signed.has(id) ? kind : null,
    });
    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [
      generated(eddId, "enhanced_due_diligence", "verstaerkte-pruefung.pdf", "enhanced_due_diligence"),
      generated(formId, "lead_self_disclosure", "patientenformular.pdf", null),
    ]));
    // Owner decision 2026-10-11: signed only with the scan or a QES.
    let oneClickAttempts = 0;
    await page.route("**/api/v1/documents/*/mark-signed", (route) => {
      oneClickAttempts += 1;
      return json(route, { error: "signature_evidence_required" }, 409);
    });
    for (const id of [eddId, formId]) {
      await page.route(`**/api/v1/documents/${id}/paper-signature`, (route) => {
        signed.add(id);
        return json(route, { ok: true, document_id: id, replaced_document_id: id, signed_at: "2026-09-05T11:00:00Z" });
      });
    }
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const targets: Array<{ step: string; docsSubtab?: boolean; testId: string }> = [
      { step: "payer_compliance", testId: "lead-wizard-enhanced-check-section" },
      { step: "order_docs", docsSubtab: true, testId: "lead-wizard-self-disclosure-section" },
    ];
    for (const target of targets) {
      await wizard.locator(`[data-step="${target.step}"]`).dispatchEvent("click");
      if (target.docsSubtab) await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
      const section = wizard.getByTestId(target.testId);
      await section.getByRole("button", { name: "Unterschrift bestätigen", exact: true }).click();
      const paper = page.getByRole("dialog", { name: "Unterschrift bestätigen", exact: true });
      await paper.locator('input[type="file"]').setInputFiles({ name: "signed.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4 signed") });
      await paper.getByRole("checkbox").check();
      await paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true }).click();
      await expect(paper).toBeHidden();
      // Signed: no confirmation is offered any more, also not for the patient form without a kind.
      await expect(section.getByRole("button", { name: "Unterschrift bestätigen", exact: true })).toHaveCount(0);
    }
    expect(oneClickAttempts).toBe(0);
  });

  test("a refused paper signature offers the way to what blocks it (DEV 2026-10-28)", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const eddId = "00000000-0000-0000-0000-000000000983";
    const formId = "00000000-0000-0000-0000-000000000984";
    const generated = (id: string, template: string, filename: string) => ({
      id, lead_id: leadId, auto_name: filename, original_filename: filename,
      generated_template_id: template, mime_type: "application/pdf", file_size: 2048,
      created_at: "2026-09-05T10:00:00Z", has_stored_file: true, is_latest_version: true,
      signed_at: null, compliance_kind: null,
    });
    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [
      generated(eddId, "enhanced_due_diligence", "verstaerkte-pruefung.pdf"),
      generated(formId, "lead_self_disclosure", "patientenformular.pdf"),
    ]));
    // The payer gate (Timur Testov: the paying guardian's source of funds) and a risk refusal.
    await page.route(`**/api/v1/documents/${eddId}/paper-signature`, (route) => json(route, {
      error: "payer_gate_blocked",
      message: "GMED signs only after the client and the payer: Source of funds is missing",
      reasons: ["payer_source_of_funds_missing"],
    }, 409));
    await page.route(`**/api/v1/documents/${formId}/paper-signature`, (route) => json(route, {
      error: "risk_review_required", code: "risk_review_required", message: "A risk review decision is required",
    }, 409));
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const tryToSign = async (testId: string) => {
      await wizard.getByTestId(testId).getByRole("button", { name: "Unterschrift bestätigen", exact: true }).click();
      const paper = page.getByRole("dialog", { name: "Unterschrift bestätigen", exact: true });
      await paper.locator('input[type="file"]').setInputFiles({ name: "signed.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4 signed") });
      await paper.getByRole("checkbox").check();
      await paper.getByRole("button", { name: "Als unterschrieben speichern", exact: true }).click();
      return paper;
    };

    await wizard.locator('[data-step="payer_compliance"]').dispatchEvent("click");
    let paper = await tryToSign("lead-wizard-enhanced-check-section");
    await expect(paper.getByRole("alert")).toContainText("GMED unterschreibt zuletzt");
    const toPayer = paper.getByTestId("paper-signature-error-jump");
    await expect(toPayer).toHaveText(/zahlenden Person|Kostenübernehmer/);
    await toPayer.click();
    await expect(paper).toBeHidden();
    await expect(page.locator("#lead-wizard-payer-declaration")).toBeInViewport();

    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    paper = await tryToSign("lead-wizard-self-disclosure-section");
    const toRisk = paper.getByTestId("paper-signature-error-jump");
    await expect(toRisk).toHaveText("Zur Risikobewertung");
    await toRisk.click();
    await expect(paper).toBeHidden();
    await expect(page.locator("#lead-wizard-risk-assessment")).toBeInViewport();
  });

  test("document preview keeps mobile actions visible and omits signing for information sheets", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const leadId = "00000000-0000-0000-0000-000000000902";
    const documentId = "00000000-0000-0000-0000-000000000979";
    const filename = "Informationsblatt_Datenschutz_Ready_Lead_2026-09-05.pdf";
    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) => json(route, [{
      id: documentId,
      lead_id: leadId,
      auto_name: "Datenschutzinformation",
      original_filename: filename,
      generated_template_id: "privacy_information",
      mime_type: "application/pdf",
      file_size: 2048,
      created_at: "2026-09-05T10:00:00Z",
      has_stored_file: true,
      is_latest_version: true,
    }]));
    await page.route(`**/api/v1/documents/${documentId}/download`, (route) => route.fulfill({
      status: 200, contentType: "application/pdf", body: previewPdf,
    }));
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await wizard.getByRole("button", { name: filename, exact: true }).click();
    const preview = page.getByRole("dialog", { name: filename, exact: true });
    await expect(preview.getByRole("button", { name: "Zur Dokumentenliste", exact: true })).toBeInViewport();
    await expect(preview.getByRole("button", { name: "Datei herunterladen", exact: true })).toBeInViewport();
    await expect(preview.getByRole("button", { name: /bestätigen/ })).toHaveCount(0);
    await expect(preview.getByRole("img", { name: "PDF, Seite 1" })).toBeVisible();
    const frameBox = await preview.getByLabel("PDF zur Unterschrift", { exact: true }).boundingBox();
    expect(frameBox!.height).toBeGreaterThan(300);
    expect(frameBox!.x + frameBox!.width).toBeLessThanOrEqual(390);
    await page.screenshot({ path: test.info().outputPath("wizard-document-mobile.png") });
  });

  test("wizard footer keeps navigation visible on mobile and supports keyboard tabs", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/leads");
    await page.getByText("Lead Ready", { exact: true }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const footer = wizard.locator("footer");
    const masterTab = wizard.locator('[data-step="client"]');
    await masterTab.click();
    await expect(footer.getByText("Schritt 1 von 5")).toBeVisible();
    await expect(footer.getByRole("button", { name: "Zurück", exact: true })).toBeDisabled();
    await wizard.getByRole("tabpanel").evaluate((panel) => { panel.scrollTop = panel.scrollHeight; });
    await expect(footer.getByRole("button", { name: "Weiter", exact: true })).toBeInViewport();
    await footer.getByRole("button", { name: "Weiter", exact: true }).click();
    await expect(wizard.locator('[data-step="request"]')).toHaveAttribute("aria-selected", "true");
    await expect.poll(() => wizard.getByRole("tabpanel").evaluate((panel) => panel.scrollTop)).toBe(0);
    await footer.getByRole("button", { name: "Zurück", exact: true }).click();
    await expect(masterTab).toHaveAttribute("aria-selected", "true");
    await masterTab.focus();
    await masterTab.press("ArrowRight");
    const medicalTab = wizard.locator('[data-step="request"]');
    await expect(medicalTab).toBeFocused();
    await expect(masterTab).toHaveAttribute("aria-selected", "true");
    await medicalTab.press("Enter");
    await expect(medicalTab).toHaveAttribute("aria-selected", "true");
    await expect(wizard.getByRole("tabpanel")).toHaveAttribute("aria-labelledby", await medicalTab.getAttribute("id") ?? "");
    const footerBox = await footer.boundingBox();
    expect(footerBox).not.toBeNull();
    expect(footerBox!.x + footerBox!.width).toBeLessThanOrEqual(390);
    expect(footerBox!.y + footerBox!.height).toBeLessThanOrEqual(844);
    await page.screenshot({ path: test.info().outputPath("wizard-mobile.png") });
    await wizard.locator('[data-step="order_docs"]').dispatchEvent("click");
    await expect(footer.getByRole("button", { name: "Vertrag und Auftrag speichern", exact: true })).toBeInViewport();
    await expect(footer.getByRole("button", { name: "Zu Unterschrift & Abschluss", exact: true })).toBeInViewport();
    expect(await wizard.getByRole("tabpanel").evaluate((panel) => panel.clientHeight)).toBeGreaterThan(180);
    await page.screenshot({ path: test.info().outputPath("wizard-commercial-mobile.png") });
  });

  test("wizard footer retries failed autosave without losing entered data", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto("/leads");
    await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator('[data-step="client"]').dispatchEvent("click");
    const footer = wizard.locator("footer");
    await expect(footer.getByText("Daten gespeichert", { exact: true })).toBeVisible();
    let failed = false;
    await page.route(`**/api/v1/leads/${leadId}/update`, async (route) => {
      if (!failed && route.request().postDataJSON().first_name === "Retry Ready") {
        failed = true;
        await json(route, { error: "Temporarily unavailable" }, 503);
        return;
      }
      await route.fallback();
    });
    const firstName = wizard.locator('input[name="first_name"]');
    await firstName.fill("Retry Ready");
    await expect(footer.getByText("Änderungen nicht gespeichert", { exact: true })).toBeVisible();
    await expect(firstName).toHaveValue("Retry Ready");
    await page.screenshot({ path: test.info().outputPath("wizard-save-error.png") });
    await footer.getByRole("button", { name: "Erneut versuchen" }).click();
    await expect(footer.getByText("Daten gespeichert", { exact: true })).toBeVisible();
    await expect(footer.getByRole("alert")).toHaveCount(0);
    await wizard.getByRole("button", { name: "Schließen", exact: true }).click();
    await expect(wizard).toBeHidden();
    await page.getByRole("table").getByText("Lead Ready", { exact: true }).click();
    await wizard.locator('[data-step="client"]').dispatchEvent("click");
    await expect(firstName).toHaveValue("Retry Ready");
  });

});

test.describe("lead onboarding wizard", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      window.localStorage.setItem("gmed_lang", "de");
    });
    await installStaffApiMocks(page, {
      role: "ceo",
      email: "ceo@gmed.de",
      name: "CEO GMED",
      userId: "00000000-0000-0000-0000-000000000001",
    });
    await loginAsStaff(page, "ceo@gmed.de");
  });

  test("reused parent profile survives a failed bootstrap read and explicit retry", async ({ page }) => {
    await installStaffApiMocks(page, { role: "ceo", reusedParentProfile: true });
    const createdId = "00000000-0000-0000-0000-000000000990";
    let failed = false;
    let creates = 0;
    const updates: Record<string, unknown>[] = [];
    await page.route(`**/api/v1/leads/${createdId}`, (route) => {
      if (!failed) {
        failed = true;
        return json(route, { message: "Temporary profile loading failure" }, 503);
      }
      return route.fallback();
    });
    page.on("request", (request) => {
      if (request.method() !== "POST") return;
      const path = new URL(request.url()).pathname;
      if (path === "/api/v1/leads") creates += 1;
      if (path === `/api/v1/leads/${createdId}/update`) updates.push(request.postDataJSON());
    });
    await page.goto("/leads");
    await page.getByRole("button", { name: "Neuer Lead", exact: true }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.locator("#lead-wizard-first-name").fill("Anna");
    await wizard.locator("#lead-wizard-last-name").fill("Mother");
    await setDatePickerValue(wizard.locator("#lead-wizard-birth-date"), "1985-02-03");
    await chooseComboboxOption(page, wizard.getByRole("combobox", { name: "Geschlecht laut Ausweisdokument" }), "Weiblich");
    await wizard.locator("#lead-wizard-email").fill("parent-retry@example.test");
    await wizard.locator('[data-step="request"]').dispatchEvent("click");
    await expect(wizard.getByRole("button", { name: "Erneut versuchen", exact: true })).toBeVisible();
    expect(updates).toEqual([]);
    await wizard.getByRole("button", { name: "Erneut versuchen", exact: true }).click();
    await expect.poll(() => updates.length).toBeGreaterThan(0);
    expect(updates[0]).toMatchObject({ street_address: "Inherited parent street 4", city: "Berlin", zip_code: "10115", citizenships: ["NL"] });
    expect(creates).toBe(1);
    await expect(page.getByTestId("portal-credentials-password")).toHaveCount(0);
    await wizard.locator('[data-step="client"]').dispatchEvent("click");
    await expect(wizard.locator("#lead-wizard-street")).toHaveValue("Inherited parent street 4");
  });

  test("lead table omits the inline actions column", async ({
    page,
  }) => {
    await page.goto("/leads");
    const table = page.getByRole("table");
    await expect(table.getByText("Lead Blocked")).toBeVisible();
    await expect(table.getByText("Lead Ready")).toBeVisible();
    // Repeat-intake and days-in-status columns now sit before it, so address the column by id.
    await expect(table.locator('[role="columnheader"][data-column-id="received_at"]')).toContainText("Eingegangen");
    const receivedAtCell = page
      .getByRole("row")
      .filter({ hasText: "Lead Ready" })
      .locator('[role="cell"][data-column-id="received_at"]');
    await expect(receivedAtCell).toContainText(/02\.04\.2026/);
    await expect(receivedAtCell).toContainText(/\d{2}:\d{2}/);
    await expect(page.getByRole("columnheader", { name: "Aktionen" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Vollständige Bearbeitung öffnen" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: /Konvertieren|Convert/i })).toHaveCount(0);
  });

  test("active console lead rows open the wizard while Details opens the audit sheet", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto("/leads");

    const readyRow = page.getByRole("row").filter({ hasText: "Lead Ready" });
    await readyRow.click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(wizard).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`lead=${leadId}.*view=wizard`));
    await expect(page.getByRole("button", { name: "Bearbeiten", exact: true })).toHaveCount(0);

    await wizard.getByRole("button", { name: "Lead-Details" }).click();
    await expect(page.getByRole("button", { name: "Bearbeiten", exact: true })).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`lead=${leadId}(?!.*view=wizard)`));
    await expect(wizard).toBeHidden();
  });

  test("wizard navigation stays local and loads large catalogues only when needed", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const updateRequests: string[] = [];
    const catalogueRequests: string[] = [];
    page.on("request", (request) => {
      const url = new URL(request.url());
      if (
        request.method() === "POST"
        && url.pathname.endsWith(`/leads/${leadId}/update`)
      ) {
        updateRequests.push(url.pathname);
      }
      if (
        url.pathname.endsWith("/providers/specializations")
        || url.pathname.endsWith("/providers")
        || url.pathname.endsWith("/doctors")
        || url.pathname.endsWith("/agency-services")
      ) {
        catalogueRequests.push(url.pathname);
      }
    });

    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await expect(navigation.locator('[data-step="client"]'))
      .toHaveAttribute("aria-current", "step");
    expect(catalogueRequests).toEqual([]);

    const payerStep = navigation.locator('[data-step="payer_compliance"]');
    await payerStep.click();
    await expect(payerStep).toHaveAttribute("aria-current", "step");
    await page.waitForTimeout(900);
    expect(updateRequests).toEqual([]);
    expect(catalogueRequests).toEqual([]);

    await navigation.locator('[data-step="request"]').dispatchEvent("click");
    await expect.poll(() => new Set(catalogueRequests)).toEqual(new Set([
      "/api/v1/providers",
      "/api/v1/doctors",
      "/api/v1/providers/specializations",
    ]));
    expect(catalogueRequests).not.toContain("/api/v1/agency-services");
  });

  test("wizard header archives a lead that does not belong to the service", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto("/leads");
    await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.getByRole("button", { name: "Lead archivieren" }).click();
    const confirmation = page.getByRole("dialog", { name: "Lead archivieren?" });
    await expect(confirmation).toBeVisible();

    const archiveRequest = page.waitForRequest((request) =>
      request.method() === "POST" &&
      request.url().endsWith(`/api/v1/leads/${leadId}/failed-flow`),
    );
    await confirmation.getByRole("button", { name: "Archivieren", exact: true }).click();
    const request = await archiveRequest;
    expect(request.postDataJSON()).toEqual({
      resolution: "archive",
      reason: "not_our_lead",
    });
    await expect(wizard).toBeHidden();
    await expect(page.getByText("Lead archiviert.")).toBeVisible();
  });

  test("active form lead rows open the same wizard directly", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000901";
    await page.goto("/leads");

    const intakeRow = page.getByRole("row").filter({ hasText: "Lead Blocked" });
    await intakeRow.click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(wizard).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`lead=${leadId}.*view=wizard`));
    await expect(page.getByRole("button", { name: "Bearbeiten", exact: true })).toHaveCount(0);
    await expect(wizard.getByText("Formular", { exact: true })).toBeVisible();
  });

  test("opens master data before optional wizard catalogs finish loading", async ({
    page,
  }) => {
    let releaseLookups = () => undefined;
    const lookupsGate = new Promise<void>((resolve) => {
      releaseLookups = resolve;
    });
    const delayedLookupPaths = new Set([
      "/api/v1/providers/specializations",
      "/api/v1/agency-services",
      "/api/v1/providers",
      "/api/v1/doctors",
    ]);

    await page.route("**/api/v1/**", async (route) => {
      const path = new URL(route.request().url()).pathname;
      if (delayedLookupPaths.has(path)) {
        await lookupsGate;
      }
      await route.fallback();
    });

    try {
      await page.goto("/leads");
      await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();

      const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
      await expect(wizard).toBeVisible();
      await expect(wizard.locator("#lead-wizard-first-name")).toBeVisible({
        timeout: 1_500,
      });
      releaseLookups();
      await page.waitForLoadState("networkidle");
    } finally {
      releaseLookups();
    }
  });

  for (const [relation, label, width] of [["mother", "Mutter (Elternteil)", 1440], ["father", "Vater (Elternteil)", 390], ["guardian", "Vormund, vom Gericht bestellt (kein Elternteil)", 1440]] as const) {
    test(`a child lead can be created with an explicit ${relation}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const creates: Record<string, unknown>[] = [];
      page.on("request", request => {
        if (request.method() === "POST" && new URL(request.url()).pathname === "/api/v1/leads") {
          creates.push(request.postDataJSON());
        }
      });
      await page.goto("/leads");
      await page.getByRole("button", { name: "Neuer Lead", exact: true }).click();
      const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme", exact: true });
      await wizard.locator("#lead-wizard-first-name").fill("Mia");
      await wizard.locator("#lead-wizard-last-name").fill("Example");
      await setDatePickerValue(wizard.locator("#lead-wizard-birth-date"), "2016-06-15");
      await chooseComboboxOption(page, wizard.getByRole("combobox", { name: "Geschlecht laut Ausweisdokument" }), "Weiblich");
      const medicalStep = wizard.locator('[data-step="request"]');
      // A child still requires a representative with contact information.
      await medicalStep.click();
      await expect(wizard.locator("#lead-wizard-guardian")).toContainText("Für Minderjährige");
      expect(creates).toEqual([]);
      // A guardian (Vormund) is named under the custody "guardian", stated with the new lead.
      if (relation === "guardian") {
        await chooseComboboxOption(page, wizard.getByTestId("lead-new-custody").getByRole("combobox"), "Vormund oder Pfleger");
      }
      await wizard.getByRole("button", { name: "Hinzufügen", exact: true }).click();
      const editor = page.getByTestId("trusted-contact-editor");
      await editor.getByRole("textbox", { name: "Vor- und Nachname" }).fill("Alex Example");
      await editor.getByRole("textbox", { name: "E-Mail", exact: true }).fill("parent@example.invalid");
      await chooseComboboxOption(page, editor.getByRole("combobox", { name: "Beziehung zum Kind" }), label);
      await editor.getByRole("button", { name: "Hinzufügen", exact: true }).click();
      await expect(editor).toBeHidden();
      await medicalStep.click();
      await expect(medicalStep).toHaveAttribute("aria-selected", "true");
      expect(creates).toHaveLength(1);
      expect(creates[0]).toMatchObject({
        first_name: "Mia", last_name: "Example", date_of_birth: "2016-06-15", email: null,
        trusted_contacts: [{ name: "Alex Example", email: "parent@example.invalid", relation }],
        ...(relation === "guardian" ? { custody: "guardian" } : {}),
      });
      await expect(page.getByRole("dialog", { name: "Zugang für den Patienten angelegt" })).toHaveCount(0);
      await wizard.locator('[data-step="client"]').dispatchEvent("click");
      await expect(wizard.locator("#lead-wizard-guardian")).toContainText({ mother: "Mutter", father: "Vater", guardian: "Vormund/Betreuer" }[relation]);
      await expect(wizard.locator("#lead-wizard-guardian")).toContainText("Alex Example");
      await wizard.locator("#lead-wizard-guardian").scrollIntoViewIfNeeded();
      await page.screenshot({ path: test.info().outputPath(`child-with-${relation}.png`) });
    });
  }

  test("new lead starts in the wizard and is created after valid master data", async ({
    page,
    context,
  }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const createdId = "00000000-0000-0000-0000-000000000990";
    let createRequests = 0;
    page.on("request", (request) => {
      if (
        request.method() === "POST" &&
        new URL(request.url()).pathname === "/api/v1/leads"
      ) {
        createRequests += 1;
      }
    });

    await page.goto("/leads");
    await page.getByRole("button", { name: "Neuer Lead", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(wizard).toBeVisible();
    await expect(wizard.getByText("Neuer Lead", { exact: true })).toBeVisible();
    expect(createRequests).toBe(0);

    const medicalStep = wizard.locator('[data-step="request"]');
    const firstName = wizard.locator("#lead-wizard-first-name");
    await medicalStep.click();
    await expect(firstName).toHaveAttribute("aria-invalid", "true");
    await expect(wizard.getByText("Bitte prüfen", { exact: true })).toBeVisible();
    await expect(
      wizard.getByRole("button", { name: "Kunde: Vorname: Pflichtfeld", exact: true }),
    ).toBeVisible();
    await expect(
      wizard.getByRole("button", { name: "Kunde: E-Mail-Adresse: Pflichtfeld – Login des Patienten im Portal", exact: true }),
    ).toBeVisible();
    expect(createRequests).toBe(0);

    await firstName.fill("Neue");
    await wizard.locator("#lead-wizard-last-name").fill("Person");
    await setDatePickerValue(wizard.locator("#lead-wizard-birth-date"), "1992-06-15");
    await chooseComboboxOption(
      page,
      wizard.getByRole("combobox", {
        name: "Geschlecht laut Ausweisdokument",
      }),
      "Weiblich",
    );
    await wizard.locator("#lead-wizard-email").fill("neue.person@example.com");

    const createRequest = page.waitForRequest((request) =>
      request.method() === "POST" &&
      new URL(request.url()).pathname === "/api/v1/leads",
    );
    await medicalStep.click();
    const request = await createRequest;

    // The CEO sees the patient login once; the copy buttons fill the clipboard.
    const credentials = page.getByRole("dialog", { name: "Zugang für den Patienten angelegt" });
    await expect(credentials).toBeVisible();
    await expect(credentials.getByTestId("portal-credentials-email")).toHaveText("neue.person@example.com");
    await expect(credentials.getByTestId("portal-credentials-password")).toHaveText("Kq7-mP2x-Rw9t");
    await credentials.getByRole("button", { name: "Kopieren" }).nth(1).click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("Kq7-mP2x-Rw9t");
    await credentials.getByRole("button", { name: "Nachricht kopieren" }).click();
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toContain("Passwort: Kq7-mP2x-Rw9t");

    // With e-mail set up, the same sign-in data goes out by e-mail on a click.
    await credentials.getByRole("button", { name: "EN", exact: true }).click();
    const emailRequest = page.waitForRequest((emailCall) =>
      emailCall.method() === "POST" &&
      new URL(emailCall.url()).pathname === `/api/v1/leads/${createdId}/portal-login-email`,
    );
    // The window e-mails the password it shows (4666bd14b): «Per E-Mail an <address> senden».
    await credentials.getByRole("button", { name: "Per E-Mail an neue.person@example.com senden" }).click();
    expect((await emailRequest).postDataJSON()).toEqual({
      user_id: "00000000-0000-0000-0000-000000000991",
      password: "Kq7-mP2x-Rw9t",
      language: "en",
    });
    await expect(credentials.getByTestId("portal-credentials-email-status")).toHaveText(
      "Gesendet an neue.person@example.com · 05.10.2026 15:42",
    );
    await credentials.getByRole("button", { name: "Fertig" }).click();
    await expect(credentials).toBeHidden();

    expect(request.postDataJSON()).toMatchObject({
      first_name: "Neue",
      last_name: "Person",
      email: "neue.person@example.com",
      source: "manual",
    });
    await expect(page).toHaveURL(new RegExp(`lead=${createdId}.*view=wizard`));
    await expect(
      medicalStep,
    ).toHaveAttribute("aria-current", "step");
    expect(createRequests).toBe(1);

    expect(request.postDataJSON().repeat_patient_id).toBeUndefined();
    expect(request.postDataJSON().creation_key).toMatch(/^[0-9a-f-]{36}$/);
    await wizard.locator('[data-step="client"]').dispatchEvent("click");
    await expect(firstName).toHaveValue("Neue");
    await expect(wizard.locator("#lead-wizard-last-name")).toHaveValue("Person");
    await expect(wizard.getByText("Daten gespeichert", { exact: true })).toBeVisible();
    await wizard.getByRole("button", { name: "Schließen", exact: true }).click();
    await expect(wizard).toBeHidden();
    await expect(page.getByRole("table").getByText("Person Neue", { exact: true })).toBeVisible();
    await page.getByRole("table").getByText("Person Neue", { exact: true }).click();
    await expect(wizard).toBeVisible();
    await wizard.locator('[data-step="client"]').dispatchEvent("click");
    await expect(wizard.locator("#lead-wizard-first-name")).toHaveValue("Neue");
    expect(createRequests).toBe(1);

  });

  test("wizard localizes backend errors in German and Russian", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.route(`**/api/v1/leads/${leadId}/update`, (route) => {
      if (route.request().method() !== "POST") return route.fallback();
      return json(route, {
        error: "unprocessable_entity",
        message: "Invalid legal_sex",
      }, 422);
    });

    // Step tabs navigate without saving; opening the release step saves the lead first.
    await page.goto(`/leads?lead=${leadId}&view=wizard`);
    const germanWizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(germanWizard).toBeVisible();
    await germanWizard.getByRole("tab", { name: /Unterschrift & Abschluss/i }).click();
    await expect(germanWizard.getByText("Geschlecht laut Ausweisdokument auswählen", { exact: true })).toBeVisible();
    // The raw server text may only appear inside the technical request detail under the message.
    await expect(germanWizard.getByText("Invalid legal_sex", { exact: true })).toHaveCount(0);

    await page.goto("/leads");
    await page.getByRole("button", { name: "Sprache wechseln" }).click();
    await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();
    const russianWizard = page.getByRole("dialog", { name: "Оформление обращения" });
    await expect(russianWizard).toBeVisible();
    await russianWizard.getByRole("tab", { name: /Подписание и завершение/i }).click();
    await expect(russianWizard.getByText("Выберите пол по документам", { exact: true })).toBeVisible();
    await expect(russianWizard.getByText("Invalid legal_sex", { exact: true })).toHaveCount(0);
  });

  for (const demoAccepted of [true, false]) {
    test(`intake confirmation accepts unsigned DEMO documents only with DEV credit: ${demoAccepted}`, async ({ page }) => {
      const leadId = "00000000-0000-0000-0000-000000000902";
      const qualifyRequests = await mockLeadAwaitingIntakeConfirmation(page, leadId, [], demoAccepted);
      await page.goto(`/leads?lead=${leadId}&view=wizard`);
      const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
      await wizard.getByRole("tab", { name: /Unterschrift & Abschluss/i }).click();
      await confirmIntakeFromRelease(wizard);
      if (demoAccepted) {
        await expect.poll(() => qualifyRequests).toEqual([{ status: "qualified" }]);
      } else {
        await expect(wizard.getByRole("tab", { name: /Auftrag & Dokumente/i })).toHaveAttribute("aria-current", "step");
        expect(qualifyRequests).toEqual([]);
      }
    });
  }

  test("wizard lists every server-side field blocking qualification", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    // Only the qualification gate (POST /qualify) answers with blocking fields; the wizard
    // requests it when staff confirm the intake from the release step.
    const qualifyRequests = await mockLeadAwaitingIntakeConfirmation(page, leadId, [
      "Birth date is missing",
      "Healthcare consent is missing",
    ]);

    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await navigation.getByRole("tab", { name: /Unterschrift & Abschluss/i }).click();
    const intakeCompletion = page.waitForRequest((request) =>
      request.method() === "POST" && request.url().endsWith("/intake-completion"),
    );
    await confirmIntakeFromRelease(wizard);
    // Confirming the intake completes the prospect case first, then asks the server to qualify.
    expect((await intakeCompletion).postDataJSON()).toEqual({ completed: true, hauptanfragegrund: "Orthopedic consultation" });
    await expect.poll(() => qualifyRequests).toEqual([{ status: "qualified" }]);

    await expect(wizard.getByText("Bitte prüfen", { exact: true })).toBeVisible();
    await expect(
      wizard.getByRole("button", { name: "Kunde: Geburtsdatum angeben", exact: true }),
    ).toBeVisible();
    await expect(
      wizard.getByRole("button", {
        name: "Auftrag & Dokumente: Einwilligung zur Verarbeitung von Gesundheitsdaten einholen",
        exact: true,
      }),
    ).toBeVisible();
    await expect(wizard.getByText("Eingegebene Daten prüfen", { exact: true })).toHaveCount(0);
  });

  test("wizard renders five onboarding stages and catalog-backed specialties", async ({
    page,
  }) => {
    const readyLeadId = "00000000-0000-0000-0000-000000000902";
    await page.goto(`/leads?lead=${readyLeadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(wizard).toBeVisible();
    const [wizardBox, viewport] = await Promise.all([
      wizard.boundingBox(),
      page.evaluate(() => ({ width: window.innerWidth, height: window.innerHeight })),
    ]);
    expect(wizardBox).not.toBeNull();
    expect(Math.abs((wizardBox?.x ?? 0) + (wizardBox?.width ?? 0) / 2 - viewport.width / 2)).toBeLessThanOrEqual(2);
    expect(Math.abs((wizardBox?.y ?? 0) + (wizardBox?.height ?? 0) / 2 - viewport.height / 2)).toBeLessThanOrEqual(2);
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await expect(navigation.getByRole("tab")).toHaveCount(5);
    await expect(navigation.getByRole("tab", { name: /Auftrag & Dokumente/i })).toBeVisible();
    // The client's own message is shown prominently; questionnaire metadata expands on demand.
    await expect(wizard.getByText("Kundennachricht", { exact: true })).toBeVisible();
    await expect(
      wizard.getByText("Please coordinate an orthopedic consultation and airport transfer.", { exact: true }),
    ).toBeVisible();
    await wizard.getByTestId("lead-wizard-questionnaire-facts").locator("button").first().click();
    await expect(wizard.getByText("Fragebogen", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Eingangskanal", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Formulartyp", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Website-Assistent", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Russisch (ru)", { exact: true })).toBeVisible();
    await expect(wizard.getByRole("textbox", { name: "WhatsApp" })).toHaveValue("+49 30 100002");
    await expect(wizard.getByText("Ausweisdokument", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Krankenversicherung vorhanden", { exact: true })).toBeVisible();
    await expect(
      wizard.getByText("Ein Patient wird erst nach der finalen Freigabe angelegt."),
    ).toHaveCount(0);
    await expect(wizard.getByRole("button", { name: "Patient anlegen" })).toHaveCount(0);
    // The footer offers step navigation; there is no earlier step on the first one.
    await expect(wizard.getByRole("button", { name: "Zurück", exact: true })).toBeDisabled();
    await expect(wizard.getByRole("button", { name: "Weiter", exact: true })).toBeEnabled();

    const discoverySource = wizard.getByRole("combobox", {
      name: "Wie sind Sie auf uns aufmerksam geworden?",
    });
    await expect(discoverySource).toBeVisible();
    await discoverySource.click();
    for (const sourceLabel of [
      "Empfehlung eines Kunden",
      "Online",
      "Empfehlung eines Mitarbeiters",
      "Empfehlung eines Arztes oder einer Klinik",
      "Partner oder Agentur",
    ]) {
      await expect(page.getByText(sourceLabel, { exact: true })).toBeVisible();
    }
    const discoverySourceRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${readyLeadId}/update`)) return false;
      const payload = request.postDataJSON() as {
        wizard_state?: { discovery_source?: string };
      };
      return payload.wizard_state?.discovery_source === "customer_referral";
    });
    await page.getByText("Empfehlung eines Kunden", { exact: true }).click();
    expect((await discoverySourceRequest).postDataJSON()).toMatchObject({
      wizard_state: { discovery_source: "customer_referral" },
    });

    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    await wizard.getByRole("textbox", { name: "Anliegen", exact: true }).fill("Orthopädische Beratung");

    // Each saved clinical entry goes straight to the lead's prospect patient record
    // (patient_first intake), not to a lead-side draft or case sections.
    const clinicalWrites: Array<{ section: string; body: Record<string, unknown> }> = [];
    page.on("request", (request) => {
      const match = /\/api\/v1\/patients\/[^/]+\/(narrative|diagnoses|medications|clinical-warnings)(?:\?|$)/.exec(request.url());
      if (request.method() === "POST" && match) clinicalWrites.push({ section: match[1], body: request.postDataJSON() });
    });
    const lastWrite = (section: string) => clinicalWrites.filter((write) => write.section === section).at(-1)?.body;

    const allergySection = wizard.getByRole("heading", { name: "Allergien" }).locator("..").locator("..");
    await allergySection.getByRole("button", { name: "Hinzufügen" }).click();
    const allergySheet = page.getByRole("dialog", { name: "Hinzufügen: Allergien" });
    await expect(allergySheet).toBeVisible();
    // Allergies are added by category since aa9089829 (2026-12-09): a drug allergy
    // is the critical category «Medikamente» with the drug named.
    await allergySheet.getByRole("checkbox", { name: /^Medikamente/ }).check();
    await allergySheet.getByRole("textbox", { name: "Welche Medikamente", exact: true }).fill("Penicillin");
    await allergySheet.getByRole("button", { name: "Speichern" }).click();

    await wizard.getByRole("button", { name: "Hauptdiagnose hinzufügen" }).click();
    const diagnosisSheet = page.getByRole("dialog", { name: "Hinzufügen: Hauptdiagnose" });
    await expect(diagnosisSheet).toBeVisible();
    await diagnosisSheet.getByRole("textbox", { name: "Diagnose", exact: true }).fill("Gonarthrose");
    await diagnosisSheet.getByRole("button", { name: "Speichern" }).click();

    const anamneseSection = wizard.getByRole("heading", { name: "Anamnese" }).locator("..").locator("..");
    await anamneseSection.getByRole("button", { name: "Neue Version" }).click();
    const anamneseSheet = page.getByRole("dialog", { name: "Neue Version: Anamnese" });
    await expect(anamneseSheet).toBeVisible();
    await anamneseSheet.getByRole("textbox", { name: "Aktuelle Anamnese" }).fill("Beschwerden seit drei Wochen");
    await anamneseSheet.getByRole("button", { name: "Speichern" }).click();

    const medicationSection = wizard.getByRole("heading", { name: "Medikation" }).locator("..").locator("..");
    await medicationSection.getByRole("button", { name: "Hinzufügen" }).click();
    const medicationSheet = page.getByRole("dialog", { name: "Hinzufügen: Medikation" });
    await expect(medicationSheet).toBeVisible();
    // The name fields are autocomplete comboboxes backed by the medication name catalogue.
    await medicationSheet.getByLabel("ACT-Bedeutung", { exact: true }).fill("Ibuprofen");
    await medicationSheet.getByLabel("ACT-Bedeutung", { exact: true }).press("Escape");
    await chooseComboboxOption(
      page,
      medicationSheet.getByRole("combobox", { name: "Darreichungsform" }),
      "Filmtabletten",
    );
    await chooseComboboxOption(
      page,
      medicationSheet.getByRole("combobox", { name: "Einnahmeform" }),
      "Oral / Per os (p.o.)",
    );
    await medicationSheet.getByRole("textbox", { name: "Dosis morgens" }).fill("1");
    await medicationSheet.getByRole("checkbox", { name: "Apothekenpflichtig" }).check();
    await medicationSheet.getByRole("button", { name: "Speichern" }).click();
    await expect.poll(() => lastWrite("medications")).toMatchObject({
      items: [{ wirkstoff: "Ibuprofen", form: "FTBL", einnahmeform: "Oral", dose_morgens: "1", apothekenpflichtig: true }],
    });

    await wizard.getByRole("button", { name: "Auf Hold setzen" }).click();
    const holdDialog = page.getByRole("dialog", { name: "Auf Hold" });
    await holdDialog
      .getByRole("checkbox", { name: "Patient nimmt das Medikament nicht" })
      .check();
    await holdDialog.getByRole("textbox", { name: "Notiz" }).fill("Vor Untersuchung pausieren");
    await holdDialog.getByRole("button", { name: "Hold speichern" }).click();
    await expect.poll(() => lastWrite("medications")).toMatchObject({
      items: [{ wirkstoff: "Ibuprofen", on_hold: true, hold_note: "Vor Untersuchung pausieren" }],
    });
    expect(lastWrite("clinical-warnings")).toMatchObject({ kind: "allergie", items: [{ label: "Penicillin", allergy_category: "medication" }] });
    expect(lastWrite("diagnoses")).toMatchObject({ items: [{ label: "Gonarthrose" }] });
    expect(lastWrite("narrative")).toMatchObject({ anamnese_aktuelle: "Beschwerden seit drei Wochen" });

    // Service wishes and catalog-backed specialties live together on Step 2 (Anliegen).
    await expect(wizard.getByText("Unbekannter Wert", { exact: true })).toHaveCount(0);
    for (const serviceLabel of [
      "Fahrdienst und Transfer",
      "Concierge-Service",
      "Bodengebundener Krankentransport",
      "Ambulanzflug",
      "Organisation von Charterflügen",
      "Keine der genannten Leistungen",
      "Ich weiß es noch nicht",
    ]) {
      await expect(wizard.getByRole("checkbox", { name: serviceLabel, exact: true })).toBeVisible();
    }
    await expect(
      wizard.getByRole("checkbox", { name: "Medizinische Behandlung", exact: true }),
    ).toBeChecked();
    const serviceCommentRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${readyLeadId}/update`)) return false;
      const payload = request.postDataJSON() as {
        wizard_state?: { service_comments?: Record<string, string> };
      };
      return payload.wizard_state?.service_comments?.driver === "Abholung am Flughafen BER um 14:30";
    });
    await wizard
      .getByRole("checkbox", { name: "Fahrdienst und Transfer", exact: true })
      .check();
    const driverComment = wizard.getByRole("textbox", {
      name: "Kommentar zur Leistung: Fahrdienst und Transfer",
    });
    // White card background; the design tokens now resolve to oklch.
    await expect(driverComment).toHaveCSS("background-color", /^(?:rgb\(255, 255, 255\)|oklch\(1 0 0\))$/);
    await driverComment.fill("Abholung am Flughafen BER um 14:30");
    expect((await serviceCommentRequest).postDataJSON()).toMatchObject({
      services: expect.arrayContaining(["driver"]),
      wizard_state: {
        service_comments: {
          driver: "Abholung am Flughafen BER um 14:30",
        },
      },
    });
    // The client sees these comments in the cabinet; the internal one stays with staff (owner 2026-11-02).
    const visibilityNote = driverComment.locator("..").getByTestId("client-visible-note");
    await expect(visibilityNote).toHaveText("");
    await expect(visibilityNote).toHaveAccessibleName("Für den Kunden im Portal sichtbar");
    await visibilityNote.hover();
    await expect(page.getByRole("tooltip")).toHaveText("Für den Kunden im Portal sichtbar");
    await driverComment.hover();
    await expect(page.getByRole("tooltip")).toBeHidden();
    await expect(wizard.getByRole("textbox", { name: "Individuelle Wünsche", exact: true })).toBeVisible();
    const internalNoteRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${readyLeadId}/update`)) return false;
      return (request.postDataJSON() as { services_internal_note?: string }).services_internal_note === "Rückruf am Dienstag";
    });
    await wizard
      .getByRole("textbox", { name: "Interner Kommentar (für den Kunden nicht sichtbar)", exact: true })
      .fill("Rückruf am Dienstag");
    await internalNoteRequest;
    await expect(wizard.getByRole("button", { name: "Angaben bestätigen" })).toHaveCount(0);

    const specialtySelect = wizard.getByRole("combobox", { name: "Fachrichtung hinzufügen" });
    await specialtySelect.click();
    await expect(page.getByText("Orthopädie", { exact: true })).toBeVisible();
    await page.getByText("Orthopädie", { exact: true }).click();
    const selectedSpecialty = wizard.getByText("Orthopädie", { exact: true });
    await expect(selectedSpecialty).toBeVisible();
    const [specialtySelectBox, selectedSpecialtyBox] = await Promise.all([
      specialtySelect.boundingBox(),
      selectedSpecialty.boundingBox(),
    ]);
    expect((selectedSpecialtyBox?.y ?? 0)).toBeGreaterThan(
      (specialtySelectBox?.y ?? 0) + (specialtySelectBox?.height ?? 0),
    );

    const orderDocsStep = navigation.getByRole("tab", { name: /Auftrag & Dokumente/i });
    await orderDocsStep.click();
    await expect(orderDocsStep).toHaveAttribute("aria-current", "step");
    await setDatePickerValue(
      wizard.locator("#lead-wizard-program-date-from"),
      "2026-09-01",
    );
    // Without an end date the order step requires attention.
    await expect(orderDocsStep).toHaveAccessibleName(/erfordert Aufmerksamkeit/);
    await setDatePickerValue(
      wizard.locator("#lead-wizard-program-date-to"),
      "2026-09-15",
    );
    await expect(
      wizard.getByRole("combobox", { name: "Leistung aus dem Katalog auswählen" }),
    ).toBeVisible();
    await expect(wizard.getByText("Kundenbedarf", { exact: true })).toBeVisible();

    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await expect(wizard.getByText("Einverständniserklärung zur Datenübermittlung", { exact: true })).toBeVisible();
    // Staff no longer preset the form's boxes (channels, transfer): only the person's own
    // choice in the cabinet ticks them (2026-10-12).
    // The long explanatory note went with the owner polish (57309ea3); the boxes stay absent.
    await expect(wizard.getByTestId("privacy-consents-own-choice-note")).toHaveCount(0);
    await expect(wizard.getByText("Kommunikationswege im Dokument", { exact: true })).toHaveCount(0);
    await expect(wizard.getByRole("checkbox", { name: "WhatsApp", exact: true })).toHaveCount(0);
    await expect(wizard.getByText("Unterlagen und Anamnese vervollständigen")).toHaveCount(0);
    await expect(wizard.getByRole("button", { name: "Anamnese abschließen" })).toHaveCount(0);
    await expect(wizard.getByRole("heading", { name: /^Rahmenvertrag/ })).toBeVisible();
    await expect(
      wizard.getByText("Diese Unterlagen gehören bis zur Freigabe dem Lead."),
    ).toHaveCount(0);
  });

  test("order specialization cards scroll without hiding the wizard footer", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const specializationNames = [
      "Allgemeinmedizin",
      "Arbeitsmedizin",
      "Geriatrie",
      "Kardiologie",
      "Neurologie",
      "Orthopädie",
    ];
    await page.route("**/api/v1/providers/specializations", (route) => json(
      route,
      specializationNames.map((name, index) => ({
        id: `00000000-0000-0000-0000-${String(211 + index).padStart(12, "0")}`,
        code: `specialization-${index + 1}`,
        name_en: name,
        name_de: name,
        name_ru: name,
        is_active: true,
        sort_order: (index + 1) * 10,
      })),
    ));

    await page.setViewportSize({ width: 2080, height: 1071 });
    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    const specialtySelect = wizard.getByRole("combobox", {
      name: "Fachrichtung hinzufügen",
    });
    for (const name of specializationNames) {
      await chooseComboboxOption(page, specialtySelect, name);
    }

    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    const list = wizard.getByTestId("lead-wizard-specialization-list");
    await expect(list).toBeVisible();
    const initialMetrics = await list.evaluate((element) => ({
      clientHeight: element.clientHeight,
      scrollHeight: element.scrollHeight,
      scrollTop: element.scrollTop,
    }));
    expect(initialMetrics.scrollHeight).toBeGreaterThan(initialMetrics.clientHeight);
    expect(initialMetrics.scrollTop).toBe(0);

    await list.focus();
    await list.evaluate((element) => element.scrollTo({ top: element.scrollHeight }));
    await expect.poll(() => list.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    await expect(wizard.getByRole("button", { name: "Zu Unterschrift & Abschluss", exact: true })).toBeVisible();
  });

  test("service checkboxes persist interpreter support and keep exclusive choices consistent", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await navigation.getByRole("tab", { name: /Anliegen/i }).click();

    const interpreter = wizard.getByRole("checkbox", {
      name: "Begleitung durch einen Dolmetscher",
      exact: true,
    });
    await expect(interpreter).toBeVisible();
    await expect(interpreter).toBeChecked();

    const interpreterDisabledRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) {
        return false;
      }
      const payload = request.postDataJSON() as {
        needs_interpreter?: boolean;
        services?: string[];
      };
      return payload.needs_interpreter === false
        && !payload.services?.includes("interpreter_support");
    });
    await interpreter.uncheck();
    const disabledRequest = await interpreterDisabledRequest;
    expect(disabledRequest.postDataJSON()).toMatchObject({ needs_interpreter: false });
    expect((await disabledRequest.response())?.ok()).toBe(true);

    await wizard.getByRole("button", { name: "Aktualisieren" }).click();
    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    await expect(interpreter).not.toBeChecked();

    const noServices = wizard.getByRole("checkbox", {
      name: "Keine der genannten Leistungen",
      exact: true,
    });
    const noneRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) {
        return false;
      }
      const payload = request.postDataJSON() as {
        needs_interpreter?: boolean;
        services?: string[];
      };
      return payload.needs_interpreter === false
        && payload.services?.length === 1
        && payload.services[0] === "none";
    });
    await noServices.check();
    expect((await noneRequest).postDataJSON()).toMatchObject({
      needs_interpreter: false,
      services: ["none"],
    });

    const interpreterEnabledRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) {
        return false;
      }
      const payload = request.postDataJSON() as {
        needs_interpreter?: boolean;
        services?: string[];
      };
      return payload.needs_interpreter === true
        && payload.services?.length === 1
        && payload.services[0] === "interpreter_support";
    });
    await interpreter.check();
    expect((await interpreterEnabledRequest).postDataJSON()).toMatchObject({
      needs_interpreter: true,
      services: ["interpreter_support"],
    });
    await expect(noServices).not.toBeChecked();
  });

  // Step tabs are free navigation since 8af89b04; the checks run when the intake is confirmed.
  test("jumping ahead with the step tabs cannot bypass document or order validation", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const qualifyRequests = await mockLeadAwaitingIntakeConfirmation(page, leadId, [], undefined, []);
    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    const requestStep = navigation.getByRole("tab", { name: /Anliegen/i });
    const orderDocsStep = navigation.getByRole("tab", { name: /Auftrag & Dokumente/i });
    const releaseStep = navigation.getByRole("tab", { name: /Unterschrift & Abschluss/i });

    await orderDocsStep.click();
    await expect(orderDocsStep).toHaveAttribute("aria-current", "step");
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const privacyConsent = wizard.getByRole("checkbox", {
      name: "Einwilligung zur Bearbeitung der Anfrage auf Papier erhalten",
      exact: true,
    });
    await privacyConsent.uncheck();

    // The request step opens, but requires attention while no specialty is chosen.
    await requestStep.click();
    await expect(requestStep).toHaveAttribute("aria-current", "step");
    await expect(requestStep).toHaveAccessibleName(/erfordert Aufmerksamkeit/);

    await releaseStep.click();
    await expect(releaseStep).toHaveAttribute("aria-current", "step");
    // The order's own issues come first, so that no lead is qualified for a
    // conversion that then stops at them (7f1c7e30).
    await confirmIntakeFromRelease(wizard);
    await expect(requestStep).toHaveAttribute("aria-current", "step");
    await expect(wizard.getByRole("alert").getByText("Mindestens eine Fachrichtung auswählen").first()).toBeVisible();
    expect(qualifyRequests).toEqual([]);

    // With the specialty chosen, the withdrawn consent stops the next try.
    await chooseComboboxOption(page, wizard.getByRole("combobox", { name: "Fachrichtung hinzufügen" }), "Orthopädie");
    await releaseStep.click();
    await expect(releaseStep).toHaveAttribute("aria-current", "step");
    await confirmIntakeFromRelease(wizard);
    await expect(orderDocsStep).toHaveAttribute("aria-current", "step");
    await expect(
      wizard.getByRole("button", {
        name: "Auftrag & Dokumente: Einwilligung zur Bearbeitung der Anfrage einholen (Kundenkabinett oder Papier)",
        exact: true,
      }),
    ).toBeVisible();
    expect(qualifyRequests).toEqual([]);
  });

  test("healthcare consent makes the complete address required", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    const consentName = "Einwilligung zur Verarbeitung von Gesundheitsdaten liegt vor";

    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const healthcareConsent = wizard.getByRole("checkbox", { name: consentName });
    await expect(healthcareConsent).toBeChecked();
    const consentRemovedRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) return false;
      return (request.postDataJSON() as { consent_healthcare?: boolean }).consent_healthcare === false;
    });
    await healthcareConsent.uncheck();
    await consentRemovedRequest;

    await navigation.getByRole("tab", { name: /Kunde/i }).click();
    const street = wizard.locator('input[name="street_address"]');
    const city = wizard.locator('input[name="city"]');
    const postalCode = wizard.locator('input[name="postal_code"]');
    await street.fill("");
    await city.fill("");
    await postalCode.fill("");
    await expect(street).not.toHaveAttribute("required", "");
    await expect(city).not.toHaveAttribute("required", "");
    await expect(postalCode).not.toHaveAttribute("required", "");

    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const consentGrantedRequest = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) return false;
      return (request.postDataJSON() as { consent_healthcare?: boolean }).consent_healthcare === true;
    });
    await wizard.getByRole("checkbox", { name: consentName }).check();
    await consentGrantedRequest;

    // Step tabs navigate freely; the missing address keeps the client step needing attention.
    const masterStep = navigation.getByRole("tab", { name: /Kunde/i });
    await expect(masterStep).toHaveAccessibleName(/erfordert Aufmerksamkeit/);
    await masterStep.click();
    await expect(masterStep).toHaveAttribute("aria-current", "step");
    await expect(street).toHaveAttribute("required", "");
    await expect(city).toHaveAttribute("required", "");
    await expect(postalCode).toHaveAttribute("required", "");
    await expect(wizard.getByText("Pflichtfeld", { exact: true }).first()).toBeVisible();
  });

  test("wizard autosave avoids redundant reloads and clinical writes", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await expect(wizard.locator('input[name="first_name"]')).toBeVisible();
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    // The request step loads its specialty catalogue once, on first open, and refreshes the
    // lead, its documents and orders and then, last, its framework contracts once
    // (refreshDocumentsState); only later reads count as repeated. Which of the two ends
    // first is a race, so the test waits for both.
    const specialtiesLoaded = page.waitForResponse((response) =>
      new URL(response.url()).pathname.endsWith("/providers/specializations"),
    );
    const stepRefreshed = page.waitForRequest((request) =>
      request.method() === "GET" && new URL(request.url()).pathname.endsWith("/framework-contracts"),
    );
    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    await Promise.all([specialtiesLoaded, stepRefreshed]);
    const repeatedReads: string[] = [];
    const clinicalWrites: string[] = [];
    page.on("request", (request) => {
      const path = new URL(request.url()).pathname.replace(/^\/api\/v1/, "");
      if (request.method() === "GET" && (
        path === `/leads/${leadId}`
        || path.startsWith("/documents")
        || path.startsWith("/cases?")
        || path.startsWith("/framework-contracts")
        || path.startsWith("/orders")
        || path.startsWith("/quotes")
        || path.startsWith("/providers/specializations")
        || path.startsWith("/agency-services")
        || path === "/cases/meta/doctors"
      )) {
        repeatedReads.push(path);
      }
      // The saved anamnesis goes to the lead's prospect patient once; the lead autosave
      // must not repeat it or write any other clinical section.
      if (request.method() === "POST" && (
        path === "/cases"
        || path.startsWith("/cases/")
        || /^\/patients\/[^/]+\/(narrative|diagnoses|medications|clinical-warnings)$/.test(path)
      )) {
        clinicalWrites.push(path.replace(/^\/patients\/[^/]+/, "/patients/:prospect"));
      }
    });

    await wizard
      .getByRole("textbox", { name: "Anliegen", exact: true })
      .fill("Orthopädische Beratung");
    const anamneseSection = wizard.getByRole("heading", { name: "Anamnese" }).locator("..").locator("..");
    await anamneseSection.getByRole("button", { name: "Neue Version" }).click();
    const anamneseSheet = page.getByRole("dialog", { name: "Neue Version: Anamnese" });
    await expect(anamneseSheet.getByRole("textbox", { name: "Aktuelle Anamnese" })).toBeVisible();
    await page.waitForTimeout(150);
    expect(repeatedReads).toEqual([]);

    const medicalAutosave = page.waitForRequest((request) => {
      if (request.method() !== "POST" || !request.url().endsWith(`/leads/${leadId}/update`)) return false;
      return (request.postDataJSON() as { additional_concerns?: string }).additional_concerns
        === "Performance-Test Anamnese";
    });
    await anamneseSheet
      .getByRole("textbox", { name: "Aktuelle Anamnese" })
      .fill("Performance-Test Anamnese");
    await anamneseSheet.getByRole("button", { name: "Speichern" }).click();
    const medicalAutosaveRequest = await medicalAutosave;
    expect(medicalAutosaveRequest.postDataJSON()).toMatchObject({
      additional_concerns: "Performance-Test Anamnese",
    });
    expect((await medicalAutosaveRequest.response())?.ok()).toBe(true);
    await page.waitForTimeout(250);
    expect(clinicalWrites).toEqual(["/patients/:prospect/narrative"]);

    await wizard.getByRole("button", { name: "Schließen" }).click();
    await expect(wizard).toBeHidden();
    await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();
    const reopenedWizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await reopenedWizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" })
      .getByRole("tab", { name: /Anliegen/i })
      .click();
    const reopenedAnamnese = reopenedWizard.getByRole("heading", { name: "Anamnese" }).locator("..").locator("..");
    await reopenedAnamnese.getByRole("button", { name: "Bearbeiten" }).click();
    await expect(page.getByRole("dialog", { name: "Bearbeiten: Anamnese" }).getByRole("textbox", { name: "Aktuelle Anamnese" }))
      .toHaveValue("Performance-Test Anamnese");
  });

  test("wizard uses clear Russian copy across all stages", async ({ page }) => {
    await page.goto("/leads");
    await page.getByRole("button", { name: "Sprache wechseln" }).click();
    await page.getByRole("row").filter({ hasText: "Lead Ready" }).click();

    const wizard = page.getByRole("dialog", { name: "Оформление обращения" });
    const navigation = wizard.getByRole("navigation", { name: "Этапы оформления" });
    await expect(navigation.getByRole("tab", { name: /Клиент/i })).toBeVisible();
    await wizard.getByTestId("lead-wizard-questionnaire-facts").locator("button").first().click();
    await expect(wizard.getByText("Канал поступления", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Тип формы", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Документ, удостоверяющий личность")).toBeVisible();

    await navigation.getByRole("tab", { name: /Обращение/i }).click();
    await wizard
      .getByRole("textbox", { name: "Причина обращения", exact: true })
      .fill("Консультация ортопеда");
    const anamneseSection = wizard.getByRole("heading", { name: "Анамнез" }).locator("..").locator("..");
    await anamneseSection.getByRole("button", { name: "Новая версия" }).click();
    const anamneseSheet = page.getByRole("dialog", { name: "Новая версия: Анамнез" });
    await anamneseSheet.getByRole("textbox", { name: "Актуальный анамнез" }).fill("Жалобы в течение трёх недель");
    await anamneseSheet.getByRole("button", { name: "Сохранить" }).click();
    await expect(wizard.getByText("Данные обращения подтверждены")).toHaveCount(0);
    await chooseComboboxOption(
      page,
      wizard.getByRole("combobox", { name: "Добавить специализацию" }),
      "Ортопедия",
    );
    await expect(wizard.getByText("Ортопедия", { exact: true })).toBeVisible();

    await navigation.getByRole("tab", { name: /Заказ и документы/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await expect(wizard.getByText("Согласие на использование и передачу персональных и медицинских данных", { exact: true })).toBeVisible();
    await expect(wizard.getByText("Заполните документы и анамнез")).toHaveCount(0);
    await expect(wizard.getByRole("button", { name: "Сохранить анамнез" })).toHaveCount(0);
    await expect(wizard.getByRole("heading", { name: /^Рамочный договор/ })).toBeVisible();
    await expect(wizard.getByRole("heading", { name: /^Смета к заказу/ })).toBeVisible();
    await expect(wizard.getByText(/кошторис/i)).toHaveCount(0);
    await expect(navigation.getByRole("tab", { name: /Подписание и завершение/i })).toBeVisible();
  });

  test("wizard lists uploaded lead files and deletes them with an audit reason", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const leadDocumentId = "00000000-0000-0000-0000-000000000972";
    let fileActive = true;

    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) =>
      json(route, fileActive ? [{
        id: leadDocumentId,
        lead_id: leadId,
        patient_id: null,
        auto_name: "Identity document",
        original_filename: "passport-alfred.pdf",
        art: "identity",
        category: "identity",
        status: "active",
        visibility: "internal",
        mime_type: "application/pdf",
        file_size: 2 * 1024 * 1024,
        has_stored_file: true,
        is_latest_version: true,
        compliance_kind: null,
        signed_at: null,
        file_deleted_at: null,
      }] : []),
    );
    await page.route(`**/api/v1/documents/${leadDocumentId}/delete`, (route) => {
      const payload = route.request().postDataJSON() as { reason?: string };
      fileActive = false;
      return json(route, {
        ok: true,
        document: {
          id: leadDocumentId,
          has_stored_file: false,
          status: "archived",
          file_deleted_at: "2026-07-11T11:30:00Z",
          file_delete_reason: payload.reason ?? null,
        },
      });
    });

    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    // Identity documents live on Step 1 (Kunde).
    await expect(wizard.getByRole("button", { name: "passport-alfred.pdf", exact: true })).toBeVisible();
    await expect(wizard.getByText("2 MB", { exact: true })).toBeVisible();
    // An unconfirmed identity document offers its confirmation action instead of a status label.
    await expect(wizard.getByRole("button", { name: "Dokument bestätigen", exact: true })).toBeVisible();

    await wizard.getByRole("button", { name: "Löschen", exact: true }).click();
    const deleteDialog = page.getByRole("dialog", { name: "Datei löschen?" });
    await expect(deleteDialog.getByText("passport-alfred.pdf", { exact: true })).toBeVisible();
    await deleteDialog.getByRole("textbox", { name: "Löschgrund" }).fill("Falsches Dokument");
    const deleteRequest = page.waitForRequest((request) =>
      request.method() === "POST" &&
      request.url().endsWith(`/api/v1/documents/${leadDocumentId}/delete`),
    );
    await deleteDialog.getByRole("button", { name: "Datei löschen", exact: true }).click();
    expect((await deleteRequest).postDataJSON()).toEqual({ reason: "Falsches Dokument" });

    await expect(deleteDialog).toBeHidden();
    await expect(wizard.getByText("passport-alfred.pdf", { exact: true })).toHaveCount(0);
    await expect(wizard.getByText("Keine Datei hochgeladen", { exact: true })).toBeVisible();
  });

  test("wizard previews PDF files inline and downloads ZIP files", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    const pdfDocumentId = "00000000-0000-0000-0000-000000000973";
    const zipDocumentId = "00000000-0000-0000-0000-000000000974";

    await page.route(`**/api/v1/documents?lead_id=${leadId}&include_archived_versions=true`, (route) =>
      json(route, [
        {
          id: pdfDocumentId,
          lead_id: leadId,
          patient_id: null,
          auto_name: "Medical report",
          original_filename: "medical-report.pdf",
          art: "medical_report",
          category: "report",
          status: "active",
          visibility: "internal",
          mime_type: "application/pdf",
          file_size: 2048,
          has_stored_file: true,
          is_latest_version: true,
          file_deleted_at: null,
        },
        {
          id: zipDocumentId,
          lead_id: leadId,
          patient_id: null,
          auto_name: "Source archive",
          original_filename: "source-files.zip",
          art: "attachment",
          category: "other",
          status: "active",
          visibility: "internal",
          mime_type: "application/zip",
          file_size: 4096,
          has_stored_file: true,
          is_latest_version: true,
          file_deleted_at: null,
        },
      ]),
    );
    await page.route(`**/api/v1/documents/${pdfDocumentId}/download`, (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/pdf",
        body: previewPdf,
      }),
    );
    await page.route(`**/api/v1/documents/${zipDocumentId}/download`, (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/zip",
        body: "PK\u0003\u0004mock-archive",
      }),
    );

    await page.goto(`/leads?lead=${leadId}`);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    // Supplementary PDF and archive uploads live under "Weitere Dokumente" in Step 4B (Auftrag & Dokumente).
    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await wizard.getByRole("button", { name: /Weitere Dokumente/ }).click();
    await expect(wizard.getByRole("button", { name: "Vorschau", exact: true })).toHaveCount(1);
    await wizard.getByRole("button", { name: "Vorschau", exact: true }).click();
    const preview = page.getByRole("dialog", { name: "medical-report.pdf" });
    await expect(preview).toBeVisible();
    await expect(preview.getByRole("img", { name: "PDF, Seite 1" })).toBeVisible();
    await expect(page.locator('[data-slot="dialog-overlay"]:visible')).toHaveCount(1);
    await preview.getByRole("button", { name: "Schließen" }).click();

    const downloadPromise = page.waitForEvent("download");
    await wizard.getByRole("button", { name: "source-files.zip", exact: true }).click();
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toBe("source-files.zip");
  });

  test("final release reflects server readiness and does not expose an early conversion", async ({
    page,
  }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.route("**/api/v1/leads/" + leadId, (route) =>
      json(route, {
        id: leadId,
        first_name: "Ready",
        last_name: "Lead",
        email: "ready.lead@example.com",
        phone: "+49 30 100002",
        country: "DE",
        street_address: "Hauptstr. 1",
        city: "Berlin",
        zip_code: "10115",
        qualification_status: "qualified",
        compliance_status: "signed",
        date_of_birth: "1990-01-01",
        legal_sex: "female",
        primary_concern_text: "Orthopedic consultation",
        additional_concerns: "Initial medical history",
        requested_specialties: ["orthopedics"],
        services: [],
        consent_healthcare: true,
        consent_privacy_practices: true,
        attachments: [],
        failed_outcome: { status: "none", reason: null, processed_at: null },
        readiness: {
          qualification_ready: true,
          conversion_ready: false,
          qualification_reasons: [],
          blocking_reasons: ["Signed DSGVO document is missing"],
          checks: [],
          steps: [
            { key: "master_data", label: "Stammdaten", ready: true },
            { key: "medical", label: "Medizinische Merkmale", ready: true },
            { key: "service", label: "Servicehistorie", ready: true },
            { key: "documents", label: "Unterlagen", ready: false },
            { key: "commercial", label: "Vertrag & Auftrag", ready: false },
            { key: "release", label: "Freigabe", ready: false },
          ],
        },
        lifecycle: {
          current_stage: "qualified",
          stage_entered_at: null,
          can_convert: false,
          can_resolve_failed: true,
          history: [],
        },
        wizard_state: { step: "master_data" },
      }),
    );

    await page.goto("/leads?lead=" + leadId);
    await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();
    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    await wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" })
      .getByRole("tab", { name: /Unterschrift & Abschluss/i })
      .click();

    await expect(wizard.getByText("Was noch fehlt")).toBeVisible();
    await expect(wizard.getByText("Unterschriebenes DSGVO-Paket fehlt (Einverständniserklärung, Anlage 1)")).toBeVisible();
    await expect(wizard.getByRole("button", { name: "Patient anlegen" })).toBeDisabled();
  });
});

test.describe("responsive staff workspace", () => {
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.addInitScript(() => {
      window.localStorage.setItem("gmed_lang", "de");
    });
    await installStaffApiMocks(page, {
      role: "patient_manager",
      email: "pm@gmed.de",
      name: "PM GMED",
      userId: "00000000-0000-0000-0000-000000000003",
    });
    await loginAsStaff(page, "pm@gmed.de");
  });

  test("keeps the workspace usable and switches appointments to the compact agenda", async ({
    page,
  }) => {
    await page.goto("/leads");

    await expect.poll(async () => (await page.locator("main").boundingBox())?.width ?? 0)
      .toBeGreaterThan(340);
    const viewport = await page.evaluate(() => ({
      clientWidth: document.documentElement.clientWidth,
      scrollWidth: document.documentElement.scrollWidth,
    }));
    expect(viewport.scrollWidth).toBeLessThanOrEqual(viewport.clientWidth);

    await page.getByRole("button", { name: "Benachrichtigungen" }).click();
    const notificationPanel = page
      .getByRole("heading", { name: "Benachrichtigungen", exact: true })
      .locator("xpath=../..");
    await expect(notificationPanel).toBeVisible();
    const notificationPanelBox = await notificationPanel.boundingBox();
    expect(notificationPanelBox?.x).toBeGreaterThanOrEqual(0);
    expect((notificationPanelBox?.x ?? 0) + (notificationPanelBox?.width ?? 0))
      .toBeLessThanOrEqual(viewport.clientWidth);

    await page.goto("/appointments");
    // The quick scope of the compact agenda is named "Heute" since the shared admin patterns (87a60b3f).
    await expect(page.getByRole("button", { name: "Heute", exact: true })).toBeVisible();
    await expect(page.locator(".appointments-calendar-shell")).toHaveCount(0);
  });

  test("fits the top bar on a phone and keeps the secondary items in a menu", async ({ page }, testInfo) => {
    const topbar = page.locator("header").filter({ has: page.locator("#topbar-page-slot") });
    for (const width of [375, 390]) {
      await page.setViewportSize({ width, height: 812 });
      await page.goto("/leads");
      const toggle = topbar.getByRole("button", { name: "Seitenleiste umschalten" });
      await expect(toggle).toBeInViewport();
      await expect(topbar.getByRole("button", { name: "Benachrichtigungen" })).toBeInViewport();
      await expect(topbar.getByRole("button", { name: "Mehr" })).toBeInViewport();
      const metrics = await topbar.evaluate((element) => ({
        scrollWidth: element.scrollWidth,
        clientWidth: element.clientWidth,
      }));
      expect(metrics.scrollWidth, `${width}: top bar does not overflow`).toBeLessThanOrEqual(metrics.clientWidth);
      // Nothing lies on top of the sidebar toggle (the DEV badge used to).
      const box = await toggle.boundingBox();
      const hit = await page.evaluate(
        ([x, y]) => document.elementFromPoint(x, y)?.closest("button")?.getAttribute("aria-label") ?? null,
        [box!.x + box!.width / 2, box!.y + box!.height / 2],
      );
      expect(hit, `${width}: sidebar toggle is not covered`).toBe("Seitenleiste umschalten");
    }

    await topbar.getByRole("button", { name: "Mehr" }).click();
    await expect(page.getByRole("menuitem", { name: /Benutzer online/ })).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("staff-topbar-phone-menu.png") });
    await page.getByRole("menuitem", { name: /Sprache wechseln/ }).click();
    await expect(topbar.getByRole("button", { name: "Ещё" })).toBeVisible();
  });

  test("keeps onboarding steps labeled, localized, and reachable on mobile", async ({ page }) => {
    const leadId = "00000000-0000-0000-0000-000000000902";
    await page.goto("/leads");
    // At phone width the leads list renders as cards rather than table rows.
    const readyLeadCell = page.getByText("Lead Ready", { exact: true }).filter({ visible: true });
    await readyLeadCell.click();

    const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme" });
    const navigation = wizard.getByRole("navigation", { name: "Schritte der Lead-Aufnahme" });
    await expect(navigation.getByRole("tab", { name: /Kunde/i })).toBeVisible();
    const wizardBox = await wizard.boundingBox();
    expect(wizardBox).not.toBeNull();
    expect(wizardBox?.x ?? -1).toBeGreaterThanOrEqual(0);
    expect((wizardBox?.x ?? 0) + (wizardBox?.width ?? 0)).toBeLessThanOrEqual(390);
    expect(wizardBox?.y ?? -1).toBeGreaterThanOrEqual(0);
    expect((wizardBox?.y ?? 0) + (wizardBox?.height ?? 0)).toBeLessThanOrEqual(844);
    let leadListRefreshes = 0;
    page.on("request", (request) => {
      if (
        request.method() === "GET" &&
        new URL(request.url()).pathname === "/api/v1/leads"
      ) {
        leadListRefreshes += 1;
      }
    });

    const refreshButton = wizard.getByRole("button", { name: "Aktualisieren" });
    const closeButton = wizard.getByRole("button", { name: "Schließen" });
    const refreshBox = await refreshButton.boundingBox();
    const closeBox = await closeButton.boundingBox();
    expect(refreshBox).not.toBeNull();
    expect(closeBox).not.toBeNull();
    expect((refreshBox?.x ?? 0) + (refreshBox?.width ?? 0)).toBeLessThanOrEqual(
      closeBox?.x ?? 0,
    );

    const firstNameInput = wizard.locator('input[name="first_name"]');
    await firstNameInput.fill("");
    await firstNameInput.blur();
    await expect(wizard.getByText("Pflichtfeld", { exact: true }).first()).toBeVisible();
    await expect(wizard.getByText("Pflichtfelder ausfüllen", { exact: true })).toHaveCount(0);
    // Step tabs navigate freely (8af89b04); the empty name keeps the client step needing attention.
    const masterStep = navigation.getByRole("tab", { name: /Kunde/i });
    await expect(masterStep).toHaveAccessibleName(/erfordert Aufmerksamkeit/);
    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    await expect(navigation.getByRole("tab", { name: /Anliegen/i })).toHaveAttribute("aria-current", "step");
    await masterStep.click();

    const autosaveRequest = page.waitForRequest((request) => {
      if (
        request.method() !== "POST" ||
        !request.url().endsWith(`/api/v1/leads/${leadId}/update`)
      ) {
        return false;
      }
      const payload = request.postDataJSON() as Record<string, unknown>;
      return payload.first_name === "Ready Autosaved";
    });
    await firstNameInput.fill("Ready Autosaved");
    const request = await autosaveRequest;
    expect(request.postDataJSON()).toMatchObject({
      first_name: "Ready Autosaved",
      wizard_state: {
        step: "client",
        commercial_draft: {
          lines: expect.any(Array),
        },
      },
    });
    expect((await request.response())?.ok()).toBe(true);
    await expect(wizard.getByText("Änderungen gespeichert", { exact: true })).toHaveCount(0);
    await page.evaluate((entityId) => {
      window.dispatchEvent(new CustomEvent("gmed:realtime-event", {
        detail: {
          type: "lead.updated",
          entity_type: "lead",
          entity_id: entityId,
        },
      }));
    }, leadId);
    await page.waitForTimeout(400);
    expect(leadListRefreshes).toBe(0);

    await closeButton.click();
    await expect(wizard).toBeHidden();
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await expect.poll(() => leadListRefreshes).toBeGreaterThan(0);
    await readyLeadCell.click();
    await expect(wizard.locator('input[name="first_name"]')).toHaveValue(
      "Ready Autosaved",
    );

    await navigation.getByRole("tab", { name: /Anliegen/i }).click();
    await wizard
      .getByRole("textbox", { name: "Anliegen", exact: true })
      .fill("Orthopädische Beratung");
    const anamneseSection = wizard.getByRole("heading", { name: "Anamnese" }).locator("..").locator("..");
    await anamneseSection.getByRole("button", { name: "Neue Version" }).click();
    const anamneseSheet = page.getByRole("dialog", { name: "Neue Version: Anamnese" });
    await anamneseSheet.getByRole("textbox", { name: "Aktuelle Anamnese" }).fill("Beschwerden seit drei Wochen");
    await anamneseSheet.getByRole("button", { name: "Speichern" }).click();

    const serviceCommentRequest = page.waitForRequest((candidate) => {
      if (
        candidate.method() !== "POST" ||
        !candidate.url().endsWith(`/api/v1/leads/${leadId}/update`)
      ) {
        return false;
      }
      const payload = candidate.postDataJSON() as {
        wizard_state?: { service_comments?: Record<string, string> };
      };
      return payload.wizard_state?.service_comments?.driver === "Abholung am BER, Terminal 1";
    });
    await wizard
      .getByRole("checkbox", { name: "Fahrdienst und Transfer", exact: true })
      .check();
    await wizard
      .getByRole("textbox", {
        name: "Kommentar zur Leistung: Fahrdienst und Transfer",
      })
      .fill("Abholung am BER, Terminal 1");
    expect((await serviceCommentRequest).postDataJSON()).toMatchObject({
      wizard_state: {
        service_comments: { driver: "Abholung am BER, Terminal 1" },
      },
    });
    await chooseComboboxOption(
      page,
      wizard.getByRole("combobox", { name: "Fachrichtung hinzufügen" }),
      "Orthopädie",
    );
    await expect(wizard.getByText("Orthopädie", { exact: true })).toBeVisible();

    await navigation.getByRole("tab", { name: /Kunde/i }).click();
    const discoverySourceRequest = page.waitForRequest((candidate) => {
      if (
        candidate.method() !== "POST" ||
        !candidate.url().endsWith(`/api/v1/leads/${leadId}/update`)
      ) {
        return false;
      }
      const payload = candidate.postDataJSON() as {
        wizard_state?: { discovery_source?: string };
      };
      return payload.wizard_state?.discovery_source === "customer_referral";
    });
    await chooseComboboxOption(
      page,
      wizard.getByRole("combobox", { name: "Wie sind Sie auf uns aufmerksam geworden?" }),
      "Empfehlung eines Kunden",
    );
    const discoveryRequest = await discoverySourceRequest;
    expect(discoveryRequest.postDataJSON()).toMatchObject({
      wizard_state: { discovery_source: "customer_referral" },
    });

    const orderDocsStep = navigation.getByRole("tab", { name: /Auftrag & Dokumente/i });
    await orderDocsStep.click();
    // The confirmed order period lives on Step 4A (Leistungen & Kalkulation).
    await setDatePickerValue(
      wizard.locator("#lead-wizard-program-date-from"),
      "2026-09-01",
    );
    await setDatePickerValue(
      wizard.locator("#lead-wizard-program-date-to"),
      "2026-09-15",
    );
    await expect.poll(async () => {
      const [navigationBox, stepBox] = await Promise.all([
        navigation.boundingBox(),
        orderDocsStep.boundingBox(),
      ]);
      if (!navigationBox || !stepBox) return false;
      return (
        stepBox.x >= navigationBox.x &&
        stepBox.x + stepBox.width <= navigationBox.x + navigationBox.width
      );
    }).toBe(true);

    const commercialAutosaveRequest = page.waitForRequest((candidate) => {
      if (
        candidate.method() !== "POST" ||
        !candidate.url().endsWith(`/api/v1/leads/${leadId}/update`)
      ) {
        return false;
      }
      const payload = candidate.postDataJSON() as {
        wizard_state?: {
          commercial_draft?: {
            lines?: Array<{ agency_service_id?: string; description?: string }>;
          };
        };
      };
      return payload.wizard_state?.commercial_draft?.lines?.[0]?.description ===
        "Transport coordination";
    });
    // Catalog options are grouped by service and list each price version ("12.500,00 € · … / unit", owner money format).
    await chooseComboboxOption(
      page,
      wizard.getByRole("combobox", { name: "Leistung aus dem Katalog auswählen" }),
      /^12\.500,00\s€/,
    );
    const commercialRequest = await commercialAutosaveRequest;
    expect(commercialRequest.postDataJSON()).toMatchObject({
      wizard_state: {
        step: "order_docs",
        commercial_draft: {
          lines: [
            expect.objectContaining({
              agency_service_id: "00000000-0000-0000-0000-000000000951",
              description: "Transport coordination",
              price: "12500.00",
            }),
          ],
        },
      },
    });
    expect((await commercialRequest.response())?.ok()).toBe(true);
    await expect(wizard.getByText("Änderungen gespeichert", { exact: true })).toHaveCount(0);

    await closeButton.click();
    await expect(wizard).toBeHidden();
    await readyLeadCell.click();
    await expect(
      navigation.getByRole("tab", { name: /Kunde/i }),
    ).toHaveAttribute("aria-current", "step");
    await expect(wizard.locator('input[name="first_name"]')).toBeVisible();
    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await expect(wizard.getByText("Transport coordination", { exact: true })).toBeVisible();
    await expect(wizard.getByText(/12\.500,00\s€/).first()).toBeVisible();

    const contractId = "00000000-0000-0000-0000-000000000961";
    const orderId = "00000000-0000-0000-0000-000000000962";
    const quoteId = "00000000-0000-0000-0000-000000000963";
    let quoteCreated = false;
    let orderCreated = false;
    let contractCreatePayload: Record<string, unknown> | null = null;
    let orderCreatePayload: {
      needs_description?: string;
      date_from?: string;
      date_to?: string;
    } | null = null;
    let signedPatient = false;
    let signedAgency = false;
    let prepaymentRequired = false;
    let commercialBasisRequests = 0;
    const commercialBasisPayloads: Array<{
      signed_patient?: boolean;
      signed_agency?: boolean;
      prepayment_required?: boolean;
      date_from?: string;
      date_to?: string;
    }> = [];
    let releaseCommercialBasis = () => undefined;
    const commercialBasisGate = new Promise<void>((resolve) => {
      releaseCommercialBasis = resolve;
    });
    let releaseAgencyConfirmation = () => undefined;
    const agencyConfirmationGate = new Promise<void>((resolve) => {
      releaseAgencyConfirmation = resolve;
    });
    let releaseQuoteReload = () => undefined;
    const quoteReloadGate = new Promise<void>((resolve) => {
      releaseQuoteReload = resolve;
    });

    await page.route("**/api/v1/framework-contracts", (route) => {
      if (route.request().method() === "POST") {
        contractCreatePayload = route.request().postDataJSON();
        return json(route, { id: contractId, status: "sent" }, 201);
      }
      return json(route, []);
    });
    await page.route("**/api/v1/orders", (route) => {
      if (route.request().method() === "POST") {
        orderCreatePayload = route.request().postDataJSON() as {
          needs_description?: string;
          date_from?: string;
          date_to?: string;
        };
        orderCreated = true;
        return json(route, { id: orderId }, 201);
      }
      return json(route, []);
    });
    await page.route("**/api/v1/orders?*", (route) =>
      json(route, orderCreated ? [{
        id: orderId,
        order_number: "A-20260711-0099",
        source_lead_id: leadId,
        signed_patient: signedPatient,
        signed_agency: signedAgency,
        prepayment_required: prepaymentRequired,
      }] : []),
    );
    // The wizard re-reads the order after saving and requires the saved service lines back.
    const orderLeistungen: Record<string, unknown>[] = [];
    await page.route(`**/api/v1/orders/${orderId}`, (route) =>
      json(route, {
        id: orderId,
        signed_patient: signedPatient,
        signed_agency: signedAgency,
        prepayment_required: prepaymentRequired,
        leistungen: orderLeistungen,
      }),
    );
    await page.route(`**/api/v1/orders/${orderId}/leistungen`, (route) => {
      // Like the server, a repeated save with the same client reference updates the line.
      const payload = route.request().postDataJSON() as Record<string, unknown>;
      const existing = orderLeistungen.findIndex((line) => line.client_reference === payload.client_reference);
      const id = existing >= 0
        ? String(orderLeistungen[existing].id)
        : `00000000-0000-0000-0000-00000000096${4 + orderLeistungen.length}`;
      const saved = {
        ...payload,
        id,
        unit_price_snapshot: String(payload.unit_price ?? "0"),
        vat_rate_snapshot: String(payload.vat_rate ?? "0"),
        currency: "EUR",
        currency_snapshot: "EUR",
        status: "planned",
      };
      if (existing >= 0) orderLeistungen[existing] = saved;
      else orderLeistungen.push(saved);
      return json(route, { id }, 201);
    });
    await page.route(`**/api/v1/orders/${orderId}/commercial-basis`, async (route) => {
      const payload = route.request().postDataJSON() as {
        signed_patient?: boolean;
        signed_agency?: boolean;
        prepayment_required?: boolean;
        date_from?: string;
        date_to?: string;
      };
      commercialBasisRequests += 1;
      commercialBasisPayloads.push(payload);
      signedPatient = payload.signed_patient ?? signedPatient;
      signedAgency = payload.signed_agency ?? signedAgency;
      prepaymentRequired = payload.prepayment_required ?? prepaymentRequired;
      if (commercialBasisRequests === 1) await commercialBasisGate;
      else if (payload.signed_agency === true) await agencyConfirmationGate;
      return json(route, { ok: true, order_id: orderId });
    });
    // The quote mirrors the saved service line, so the wizard treats it as current.
    const createdQuote = {
      id: quoteId,
      order_id: orderId,
      contract_id: contractId,
      patient_id: null,
      lead_id: leadId,
      quote_number: "KV-20260711-0099",
      status: "draft",
      total_net: "12500.00",
      total_vat: "2375.00",
      total_gross: "14875.00",
      valid_until: null,
      line_items: [{
        description: "Transport coordination", quantity: "1", unit_price: "12500.00",
        vat_rate: "19.00", is_cost_passthrough: false,
        line_net: "12500.00", line_vat: "2375.00", line_gross: "14875.00",
      }],
      notes: null,
      version_count: 1,
      current_version_number: 1,
      created_at: "2026-07-11T09:35:31Z",
      updated_at: "2026-07-11T09:35:31Z",
    };
    await page.route(`**/api/v1/orders/${orderId}/quotes`, (route) => {
      quoteCreated = true;
      return json(route, createdQuote, 201);
    });
    await page.route("**/api/v1/quotes?*", async (route) => {
      if (quoteCreated) await quoteReloadGate;
      return json(route, quoteCreated ? [createdQuote] : []);
    });

    // Owner decision 2026-10-12 (QA C2-14): the client's signature is no
    // one-click checkbox; it follows the signed order document (scan or QES).
    // Since 2026-11-30 the order's signatures are recorded in Step 4's document
    // set; Step 5 (Unterschrift & Abschluss) only shows their state.
    await navigation.getByRole("tab", { name: /Unterschrift & Abschluss/i }).click();
    await expect(wizard.getByRole("checkbox", { name: "Auftrag vom Kunden unterzeichnet" })).toHaveCount(0);
    await expect(wizard.getByTestId("lead-release-signatures").locator('[data-signature-step="client"]')).toHaveText(
      "Unterschrift des Kunden ausstehend",
    );
    const agencyConfirmationToggle = wizard.getByRole("checkbox", {
      name: "Auftrag von der Agentur bestätigt",
    });
    // The agency confirms only after the client signed: the server answers
    // 409 before (walk-through 2026-10-24), so the box is not offered yet.
    await expect(agencyConfirmationToggle).toHaveCount(0);
    // Contract validity lives on Step 4B (Vertrag & Dokumente), prepayment on Step 4A (Leistungen & Kalkulation).
    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await expect(wizard.getByRole("heading", { name: /^Rahmenvertrag/ })).toBeVisible();
    await setDatePickerValue(wizard.locator("#lead-contract-valid-from"), "2026-08-20");
    await wizard.getByTestId("lead-wizard-order-subtab-services").click();
    // The first save creates the order.
    await wizard.getByRole("checkbox", { name: "Vorauszahlung erforderlich" }).check();
    await expect.poll(() => commercialBasisRequests).toBe(1);
    expect(contractCreatePayload).toMatchObject({ valid_from: "2026-08-20" });
    expect(contractCreatePayload).not.toHaveProperty("valid_to");
    expect(orderCreatePayload?.needs_description).toContain("Kundennachricht");
    expect(orderCreatePayload?.needs_description).toContain("Kann anreisen: Ja");
    expect(orderCreatePayload?.needs_description).toContain("Reisedokumente: Ja");
    expect(orderCreatePayload?.needs_description).toContain("Dolmetscher benötigt");
    expect(orderCreatePayload?.needs_description).toContain("Kommentare zu Leistungen");
    expect(orderCreatePayload?.needs_description).toContain(
      "Limousinenservice und privater Fahrer: Abholung am BER, Terminal 1",
    );
    expect(orderCreatePayload).toMatchObject({
      date_from: "2026-09-01",
      date_to: "2026-09-15",
    });
    expect(commercialBasisPayloads[0]).toMatchObject({
      date_from: "2026-09-01",
      date_to: "2026-09-15",
      prepayment_required: true,
    });
    // A cached client signature is never sent: it would undo a scan recorded meanwhile.
    expect(commercialBasisPayloads[0]).not.toHaveProperty("signed_patient");
    // The client's signature is recorded meanwhile (the scan of the signed order).
    signedPatient = true;
    releaseCommercialBasis();
    // After the service lines are saved, the order total is recalculated from what the server kept.
    await expect.poll(() => commercialBasisRequests).toBe(2);
    expect(commercialBasisPayloads[1]).toEqual({ total_estimated: "14875.00" });

    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    const orderRowToggle = wizard.locator("#lead-wizard-order-document").getByRole("button", { name: "Einzelauftrag", exact: true });
    if ((await orderRowToggle.getAttribute("aria-expanded")) !== "true") await orderRowToggle.click();
    await expect(agencyConfirmationToggle).toBeEnabled();

    await agencyConfirmationToggle.check();
    // The confirmation shows at once; since 3cffe0f2 the wizard stays busy until it is saved.
    await expect(agencyConfirmationToggle).toBeChecked();
    await expect.poll(() => commercialBasisRequests).toBe(3);
    expect(commercialBasisPayloads[2]).toEqual({ signed_agency: true });
    await expect(agencyConfirmationToggle).toBeDisabled();
    await expect(wizard.locator("footer").getByText("Wird gespeichert…", { exact: true })).toBeVisible();
    releaseAgencyConfirmation();
    await expect(agencyConfirmationToggle).toBeEnabled();
    await expect(agencyConfirmationToggle).toBeChecked();
    await agencyConfirmationToggle.uncheck();
    await expect.poll(() => commercialBasisRequests).toBe(4);
    expect(commercialBasisPayloads[3]).toEqual({ signed_agency: false });
    await expect(agencyConfirmationToggle).toBeEnabled();
    // Without an amount the prepayment would block the estimate.
    await navigation.getByRole("tab", { name: /Auftrag & Dokumente/i }).click();
    await wizard.getByTestId("lead-wizard-order-subtab-services").click();
    await wizard.getByRole("checkbox", { name: "Vorauszahlung erforderlich" }).uncheck();
    await expect.poll(() => commercialBasisRequests).toBe(5);
    expect(commercialBasisPayloads[4]).toMatchObject({ prepayment_required: false });
    await expect(
      wizard.getByRole("button", { name: "Kostenvoranschlag erstellen" }),
    ).toBeEnabled();

    await wizard.getByRole("button", { name: "Kostenvoranschlag erstellen" }).click();
    // The new quote shows at once; the wizard stays busy until the lead is reloaded.
    await expect(
      wizard.getByText("Kostenvoranschlag wartet auf die Unterschrift des Kunden", { exact: true }),
    ).toBeVisible();
    const recalculate = wizard.getByRole("button", { name: "Neu berechnen" });
    await expect(recalculate).toBeDisabled();
    releaseQuoteReload();
    await expect(recalculate).toBeEnabled();
    await expect(
      wizard.getByText("Kostenvoranschlag wartet auf die Unterschrift des Kunden", { exact: true }),
    ).toBeVisible();
    // Owner decision 2026-11-11: no one-click acceptance. Without the estimate
    // document the step asks for it first, then for the client's signature.
    await expect(wizard.getByRole("button", { name: "Kostenvoranschlag annehmen", exact: true })).toHaveCount(0);
    await expect(wizard.getByTestId("lead-wizard-estimate-signature-hint")).toContainText(
      "Erstellen Sie zuerst den Kostenvoranschlag zum Einzelauftrag",
    );
  });
});

test("repeat examination is the single patient entry to the order wizard", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("gmed_lang", "de"));
  await page.routeWebSocket("**/api/**", socket => socket.close());
  await installStaffApiMocks(page);
  await loginAsStaff(page, "admin@gmed.de");
  const patientId = "00000000-0000-0000-0000-000000000301";
  const writes: string[] = [];
  page.on("request", request => { if (request.method() === "POST") writes.push(new URL(request.url()).pathname); });
  await page.route(`**/api/v1/patients/${patientId}/repeat-intakes`, route => json(route, []));
  await page.route(`**/api/v1/patients/${patientId}/clinical`, route => json(route, { narrative: { id: "narrative-test", anamnese_aktuelle: "Synthetic follow-up history", is_active: true } }));
  await page.route(`**/api/v1/patients/${patientId}/medication-import-history*`, route => json(route, { items: [], total: 0 }));
  await page.route(`**/api/v1/patients/${patientId}/recheck`, route => json(route, { passport_expiry: null, document_alerts: { missing_count: 0, missing_documents: [] } }));
  await page.route("**/api/v1/framework-contracts?**", route => json(route, []));
  await page.route("**/api/v1/documents?**", route => json(route, []));
  await page.goto(`/patients/${patientId}`);
  await expect(page.getByRole("button", { name: "Auftrag anlegen", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Erneute Anfrage", exact: true }).click();
  const wizard = page.getByRole("dialog", { name: "Lead-Aufnahme", exact: true });
  await expect(wizard.getByRole("tab")).toHaveCount(5);
  await expect(wizard.getByRole("tab", { name: /Auftrag & Prüfung/ })).toBeVisible();
  await expect(wizard.getByRole("tab", { name: /Anliegen/ })).toBeVisible();
  await wizard.getByRole("button", { name: "Schließen", exact: true }).click();
  await expect(wizard).toBeHidden();
  await page.goto(`/patients/${patientId}?tab=orders`);
  await expect(page.getByRole("button", { name: "Erneute Anfrage", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Auftrag anlegen", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Erneute Anfrage", exact: true }).click();
  await expect(wizard.getByRole("tab")).toHaveCount(5);
  expect(writes.filter(path => /order-intakes|leads|prospect/.test(path))).toEqual([]);
});

test("leads page hides patient document review for an unconverted lead linked to an active patient", async ({page}) => {
  await page.addInitScript(() => localStorage.setItem("gmed_lang", "ru"));
  await page.routeWebSocket("**/api/**", socket => socket.close());
  await installStaffApiMocks(page);
  await loginAsStaff(page, "admin@gmed.de");
  const leadId = "00000000-0000-0000-0000-000000000902";
  const patientId = "00000000-0000-0000-0000-000000000301";
  const reviewReads: string[] = [];
  page.on("request", request => { if (new URL(request.url()).pathname.endsWith("/recheck")) reviewReads.push(request.url()); });
  await page.route(`**/api/v1/leads/${leadId}`, route => json(route, {
    id: leadId, first_name: "Ready", last_name: "Lead", qualification_status: "in_progress", compliance_status: "pending",
    intake_model: "patient_first", prospect_patient_id: patientId, prospect_patient_lifecycle: "active", converted_patient_id: null,
    wizard_state: {}, services: [], attachments: [], readiness: {conversion_ready: false, blocking_reasons: [], steps: [], checks: []},
  }));
  await page.goto(`/leads?lead=${leadId}&view=wizard`);
  const wizard = page.getByRole("dialog", {name: "Оформление обращения", exact: true});
  await expect(wizard.getByRole("tab")).toHaveCount(5);
  await expect(wizard.getByRole("tab", {name: /Заказ и проверка/})).toHaveCount(0);
  await wizard.getByRole("tab", {name: /Заказ и документы/}).click();
  await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
  await expect(wizard.getByText("Проверка документов пациента", {exact: true})).toHaveCount(0);
  await expect(wizard.getByText("Сохранённые договоры пациента", {exact: true})).toHaveCount(0);
  await expect(wizard.getByRole("heading", {name: "Согласие на использование и передачу персональных и медицинских данных", exact: true})).toBeVisible();
  expect(reviewReads).toEqual([]);
  await page.screenshot({path: "test-results/design-qa/leads-linked-patient-documents-ru.png", animations: "disabled"});
});
