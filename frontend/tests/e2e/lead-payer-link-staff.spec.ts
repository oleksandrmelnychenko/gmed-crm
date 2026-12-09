import { expect, test, type Page } from "@playwright/test";
import { startClockAt } from "./helpers";

// The payer's own link in the staff wizard (contract phase 3a, section 6):
// the panel "Zahler-Link" in "Wer zahlt" and the payer's answers in "Angaben
// des Patienten". Mocked API that behaves like the contract, synthetic data.

// The lead the wizard harness opens through "Lead intake".
const leadId = "00000000-0000-0000-0000-000000000222";

const lead = {
  id: leadId,
  first_name: "Mia",
  last_name: "Muster",
  email: "anna.muster@example.com",
  primary_language: "ru",
  qualification_status: "in_progress",
  intake_model: "patient_first",
  repeat_patient_id: null,
  wizard_state: {},
  services: [],
  attachments: [],
  readiness: { conversion_ready: false, blocking_reasons: [], steps: [], checks: [] },
};

/** A third-party person who pays, with the lead's consent to contact him. */
const declaration = {
  payer_kind: "third_party",
  acts_on_own_account: true,
  own_account_answered: true,
  beneficial_owner_name: null,
  beneficial_owner_note: null,
  source_of_funds: "savings",
  source_of_funds_description: null,
  source_of_funds_document_id: null,
  first_name: "Viktor",
  last_name: "Zahler",
  date_of_birth: "1970-03-02",
  place_of_birth: "Wien",
  street: "Musterweg 1",
  zip: "1010",
  city: "Wien",
  country: "AT",
  citizenships: ["AT"],
  relationship: null,
  email: "viktor.zahler@example.com",
  phone: null,
  payer_informed_at: null,
  payer_informed_by: null,
  payer_type: "person",
  organisation_name: null,
  relationship_kind: "parent",
  contact_consent_at: "2026-10-05T09:30:00Z",
  updated_at: "2026-10-05T09:31:00Z",
};

/** The lead's own statements, sent with the request; the payer answers section 8. */
const portalStatements = {
  submitted_at: "2026-10-05T09:40:00Z",
  submitted_by: "self",
  identification: {
    salutation: "ms",
    former_names: null,
    birth_place: "Berlin",
    birth_country: "DE",
    habitual_residence_country: null,
    contact_channels: ["email"],
    id_document_type: "passport",
    id_document_number: "C01X00T47",
    id_issuing_authority: "Bürgeramt Mitte",
    id_issuing_country: "DE",
    id_issued_on: "2021-03-05",
    id_valid_until: "2031-03-04",
    pep_self: false,
    pep_self_details: null,
    pep_related: false,
    pep_related_details: null,
    high_risk_country: false,
    high_risk_country_code: null,
    sanctions_links: false,
    sanctions_links_details: null,
    payment_background: "Mein Vater zahlt.",
    declared_correct_at: "2026-10-05T09:40:00Z",
  },
  identification_updated_at: "2026-10-05T09:20:00Z",
  identity_documents: [],
  billing: {
    invoice_to: "payer",
    invoice_name: null,
    invoice_street: null,
    invoice_zip: null,
    invoice_city: null,
    invoice_country: null,
    invoice_email: null,
    invoice_vat_id: null,
    invoice_tax_number: null,
    payment_route_by: "payer",
    payment_method: "bank_transfer",
    payment_method_details: null,
    account_country: "AT",
    account_holder: "Viktor Zahler",
    bank_name: "Beispielbank",
    via_third_party: false,
    via_third_party_details: null,
    compliance_flags: [],
  },
  billing_updated_at: "2026-10-05T09:35:00Z",
};

type LinkState = Record<string, unknown>;

/** Nothing sent yet; the lead's request is in, so the link may be prepared and mailed. */
function freshState(patch: LinkState = {}): LinkState {
  return {
    mode: "link",
    can_send: true,
    can_prepare: true,
    blocked_reason: null,
    mail_available: true,
    link: null,
    estimated_total_eur: null,
    questionnaire: null,
    ...patch,
  };
}

/** A link the server sent at 12:00 Berlin time (10:00 UTC). */
function sentLink(patch: LinkState = {}): LinkState {
  return {
    status: "sent",
    email: "viktor.zahler@example.com",
    language: "de",
    sent_at: "2026-10-06T10:00:00Z",
    sent_by_name: "Intake QA",
    expires_at: "2026-11-05T10:00:00Z",
    opened_at: null,
    verified_at: null,
    revoked_at: null,
    revoked_reason: null,
    last_email_status: "sent",
    ...patch,
  };
}

/** A link prepared for manual sharing: no e-mail went out, so no `sent_at` (server 2026-10-29). */
function preparedLink(patch: LinkState = {}): LinkState {
  return sentLink({ status: "prepared", sent_at: null, created_at: "2026-10-06T11:00:00Z", last_email_status: null, ...patch });
}

/** The ready-made invitation texts the server renders once per prepared link. */
function invitationMessages(url: string): Record<string, string> {
  return {
    de: `Guten Tag Herr Zahler,\nbitte füllen Sie den Fragebogen für Mia Muster aus: ${url}`,
    en: `Dear Mr Zahler,\nplease fill in the questionnaire for Mia Muster: ${url}`,
    ru: `Здравствуйте, господин Zahler,\nпожалуйста, заполните анкету для Mia Muster: ${url}`,
  };
}

/**
 * What the payer sent through the link at 12:30: a PEP (a hint) and a second
 * citizenship on the black list (owner rule 2026-10-07: level 2), no proof of
 * funds yet.
 */
function answeredQuestionnaire(patch: LinkState = {}): LinkState {
  return {
    patient_name: "Mia Muster",
    source: "link",
    payer_type: "person",
    state: "submitted",
    email: "viktor.zahler@example.com",
    email_confirmed_at: "2026-10-06T10:05:00Z",
    privacy: {
      acknowledged_at: "2026-10-06T10:06:00Z",
      text_version: "payer-privacy-2026-10-06",
      contact_channels: ["email"],
      ip: "203.0.113.7",
    },
    answers: {
      salutation: "mr",
      first_name: "Viktor",
      last_name: "Zahler",
      date_of_birth: "1970-03-02",
      birth_place: "Wien",
      birth_country: "AT",
      citizenships: ["AT", "IR"],
      street: "Musterweg 1",
      zip: "1010",
      city: "Wien",
      country: "AT",
      language: "de",
      id_document_type: "passport",
      id_document_number: "P1234567",
      id_issuing_authority: "BH Wien",
      id_issuing_country: "AT",
      id_issued_on: "2020-01-15",
      id_valid_until: "2030-01-14",
      relationship_kind: "parent",
      occupation: "Ingenieur",
      funds_sources: ["employment", "savings"],
      funds_description: "Gehalt und Ersparnisse",
      pep_self: true,
      pep_self_details: "Bürgermeister 2019–2024",
      pep_related: false,
      high_risk_country: false,
      sanctions_links: false,
    },
    payment_route: { payment_method: "bank_transfer", asked: true },
    identity_documents: [{ id: "doc-payer-id", file_name: "viktor-pass.pdf", uploaded_at: "2026-10-06T10:10:00Z", reviewed: false }],
    funds_proof_documents: [],
    funds_proof_required: true,
    missing_for_submit: [],
    declared_correct_at: "2026-10-06T10:30:00Z",
    submitted_at: "2026-10-06T10:30:00Z",
    check_level: 2,
    check_reasons: ["payer_citizenship_blacklist"],
    updated_at: "2026-10-06T10:30:00Z",
    adopted_at: "2026-10-06T10:30:00Z",
    ...patch,
  };
}

type Calls = {
  /** Bodies of `POST /leads/{id}/payer-link` with `delivery: "manual"`: a new link for the dialog. */
  prepares: Record<string, unknown>[];
  /** Bodies of the same POST with the prepared `token`: the e-mail of that link. */
  sends: Record<string, unknown>[];
  revokes: number;
  estimates: Record<string, unknown>[];
  /** Bodies of `POST /leads/{id}/payer-declaration/payment-route` (owner 2026-10-26). */
  routes: Record<string, unknown>[];
  /** Bodies of `PUT /leads/{id}/payer-questionnaire/identity-document-data` (owner 2026-11-21). */
  idData: Record<string, unknown>[];
};

type MountOptions = {
  /** `GET /leads/{id}/enhanced-check` (owner rule 2026-10-07); unset: the catch-all answer. */
  enhancedCheck?: Record<string, unknown>;
  /** The lead's wizard state, e.g. staff's PEP answers. */
  wizardState?: Record<string, unknown>;
};

async function mount(
  page: Page,
  lang: "ru" | "de",
  initial: LinkState,
  portal: Record<string, unknown> = {},
  options: MountOptions = {},
) {
  await startClockAt(page);
  // `token`: the raw token of the newest prepared link; the server keeps only its hash.
  const state = { link: initial, declaration: { ...declaration } as Record<string, unknown>, token: null as string | null };
  const calls: Calls = { prepares: [], sends: [], revokes: 0, estimates: [], routes: [], idData: [] };
  await page.addInitScript((value) => {
    localStorage.setItem("gmed_lang", value);
    localStorage.setItem("gmed_access_token", "lead-payer-link-staff-token");
  }, lang);
  await page.routeWebSocket("**/api/**", (socket) => socket.close());
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname.replace("/api/v1", "");
    const method = request.method();
    let response: unknown = [];
    if (path === "/me") {
      response = { id: "payer-link-user", email: "intake@example.com", name: "Intake QA", role: "ceo", created_at: "2026-01-01T00:00:00Z" };
    } else if (path === "/sanctions/check") {
      response = { status: "clear", list_version_date: "2026-10-01" };
    } else if (path === `/leads/${leadId}`) {
      response = options.wizardState ? { ...lead, wizard_state: options.wizardState } : lead;
    } else if (path === `/leads/${leadId}/enhanced-check` && options.enhancedCheck) {
      response = options.enhancedCheck;
    } else if (path === `/leads/${leadId}/portal-intake`) {
      response = {
        lead_id: leadId,
        fill_mode: "patient",
        patient_fields: {},
        patient_payer: null,
        progress: { filled: 12, total: 12, documents: 0, submitted_at: "2026-10-05T09:40:00Z" },
        consents: [],
        uploads: [],
        uploads_hidden: false,
        guardians: { links: [], candidates: [] },
        minor: false,
        can_issue: true,
        can_review_uploads: true,
        ...portalStatements,
        ...portal,
      };
    } else if (path === `/leads/${leadId}/payer-declaration/payment-route` && method === "POST") {
      // Like the server: the sent keys replace the route, staff are its source now.
      const body = request.postDataJSON() as Record<string, unknown>;
      calls.routes.push(body);
      state.declaration = { ...state.declaration, ...body, payment_route_source: "staff", updated_at: "2026-10-06T12:00:00Z" };
      response = {
        declaration: state.declaration,
        status: {
          complete: true,
          missing: [],
          cost_assumption: { required: false, document_id: null, current: false, signed: false, signed_at: null },
          order_id: null,
          order_number: null,
          client_signed_order: false,
          agency_signed_order: false,
          agency_may_sign: false,
          agency_blocking: [],
          aml_countries: ["AT"],
        },
      };
    } else if (path === `/leads/${leadId}/payer-declaration`) {
      response = {
        declaration: state.declaration,
        status: {
          complete: true,
          missing: [],
          cost_assumption: { required: false, document_id: null, current: false, signed: false, signed_at: null },
          order_id: null,
          order_number: null,
          client_signed_order: false,
          agency_signed_order: false,
          agency_may_sign: false,
          agency_blocking: [],
          aml_countries: ["AT"],
        },
      };
    } else if (path === `/leads/${leadId}/payer-link` && method === "POST" && typeof request.postDataJSON()?.token === "string") {
      // Like the server: the prepared token is mailed as it is, without a new link; a token
      // that is no longer the lead's live link is refused as stale.
      const body = request.postDataJSON() as Record<string, unknown>;
      calls.sends.push(body);
      const current = state.link.link as LinkState | null;
      if (!current || body.token !== state.token || !["prepared", "sent", "opened", "verified"].includes(String(current.status))) {
        return route.fulfill({ status: 409, json: { code: "payer_link_stale", message: "Prepare a new payer link" } });
      }
      state.link = {
        ...state.link,
        link: { ...current, status: "sent", language: body.language, sent_at: "2026-10-06T11:00:00Z", last_email_status: "sent" },
      };
      // The invitation carries the payer notice: the payer counts as informed (contract D7).
      state.declaration = { ...state.declaration, payer_informed_at: state.declaration.payer_informed_at ?? "2026-10-06T11:00:00Z" };
      response = state.link;
    } else if (path === `/leads/${leadId}/payer-link` && method === "POST") {
      // Like the server: a submitted questionnaire needs "reopen"; the new link replaces the
      // active one and is answered once with its token and the texts, without an e-mail.
      const body = request.postDataJSON() as Record<string, unknown>;
      calls.prepares.push(body);
      if (body.delivery !== "manual") {
        return route.fulfill({ status: 422, json: { code: "invalid_field", message: "The panel prepares links only" } });
      }
      const questionnaire = state.link.questionnaire as LinkState | null;
      if (questionnaire?.submitted_at && body.reopen !== true) {
        return route.fulfill({ status: 409, json: { code: "payer_already_submitted", message: "payer_already_submitted" } });
      }
      const number = calls.prepares.length;
      const id = `payer-link-${number}`;
      state.token = `prepared-token-${number}`;
      state.link = {
        ...state.link,
        link: preparedLink({ id, language: body.language }),
        questionnaire: questionnaire && body.reopen ? { ...questionnaire, state: "draft", submitted_at: null, declared_correct_at: null } : questionnaire,
      };
      const url = `https://console.gmed.example/payer#${state.token}`;
      return route.fulfill({
        headers: { "cache-control": "no-store" },
        json: { id, token: state.token, url, email: "viktor.zahler@example.com", expires_at: "2026-11-05T10:00:00Z", messages: invitationMessages(url) },
      });
    } else if (path === `/leads/${leadId}/payer-link/revoke` && method === "POST") {
      calls.revokes += 1;
      state.link = {
        ...state.link,
        link: { ...(state.link.link as LinkState), status: "revoked", revoked_at: "2026-10-06T11:30:00Z", revoked_reason: "staff_revoked" },
      };
      response = state.link;
    } else if (path === `/leads/${leadId}/payer-link/estimated-total` && method === "POST") {
      const body = request.postDataJSON() as Record<string, unknown>;
      calls.estimates.push(body);
      state.link = { ...state.link, estimated_total_eur: body.estimated_total_eur };
      response = state.link;
    } else if (path === `/leads/${leadId}/payer-questionnaire/identity-document-data` && method === "PUT") {
      // Staff enter the payer's document data from the copy (owner 2026-11-21).
      const body = request.postDataJSON() as Record<string, unknown>;
      calls.idData.push(body);
      const questionnaire = state.link.questionnaire as LinkState;
      const data = { ...body };
      delete data.id_document_unreadable;
      const next = { ...questionnaire, answers: { ...(questionnaire.answers as Record<string, unknown>), ...data } };
      state.link = { ...state.link, questionnaire: next };
      response = next;
    } else if (path === `/leads/${leadId}/payer-link`) {
      response = state.link;
    }
    await route.fulfill({ contentType: "application/json", body: JSON.stringify(response) });
  });
  // The wizard harness of the repeat-intake spec, under its own address.
  await page.route("**/lead-payer-link-staff-harness", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `
    <html><head><meta name="viewport" content="width=device-width, initial-scale=1.0"></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    // A cold dev server answers "504 Outdated Optimize Dep" on the first import; reload like Vite's client would.
    import('/tests/e2e/fixtures/repeat-intake-harness.tsx').catch(error => {
      const reloads = Number(sessionStorage.getItem('harness-reloads') ?? 0);
      if (reloads >= 3) throw error;
      sessionStorage.setItem('harness-reloads', String(reloads + 1));
      location.reload();
    });</script></body></html>`,
    }),
  );
  await page.goto("/lead-payer-link-staff-harness");
  await page.getByRole("button", { name: "Lead intake", exact: true }).click();
  const wizard = page.getByRole("dialog", { name: lang === "ru" ? "Оформление обращения" : "Lead-Aufnahme", exact: true });
  await wizard.getByRole("tab", { name: lang === "ru" ? "Оплата и проверки" : "Zahlung & Prüfung", exact: false }).click();
  return { wizard, panel: wizard.getByTestId("lead-payer-link"), calls, state };
}

const noOverflow = (locator: ReturnType<Page["getByTestId"]>) =>
  locator.evaluate((node) => node.scrollWidth <= node.clientWidth + 1);

test("staff prepare the invitation, copy it and mail it in the chosen language, without a separate expected total", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const { wizard, panel, calls, state } = await mount(page, "de", freshState());

  // Inside "Wer zahlt", below the payer's data.
  await expect(wizard.locator("#lead-wizard-payer-declaration").getByTestId("lead-payer-link")).toBeVisible();
  await expect(panel).toContainText("Zahler-Link");
  await expect(panel.getByTestId("lead-payer-link-status")).toHaveText("Noch kein Link gesendet");
  await expect(panel.getByTestId("lead-payer-link-ready")).toHaveText(
    "Die Anfrage ist eingegangen: Der Zahler-Link kann jetzt gesendet werden",
  );
  const prepare = panel.getByRole("button", { name: "Einladung vorbereiten" });
  await expect(prepare).toBeEnabled();
  await expect(prepare).toHaveAttribute("data-highlight", "true");
  await expect(panel.getByRole("button", { name: "Link widerrufen" })).toHaveCount(0);
  // The language is chosen in the dialog, for the message.
  await expect(panel.getByRole("group", { name: "Sprache der E-Mail" })).toHaveCount(0);
  await expect(panel.getByRole("button", { name: "UA", exact: true })).toHaveCount(0);
  await panel.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-link-new-de-desktop.png"), animations: "disabled" });
  const informed = wizard.getByRole("checkbox", { name: /Die zahlende Person wurde über die Verarbeitung ihrer Daten informiert/ });
  await expect(informed).not.toBeChecked();

  await prepare.click();
  const dialog = page.getByRole("dialog", { name: "Zahler-Link", exact: true });
  await expect(dialog).toBeVisible();
  // The lead speaks Russian: the link is prepared in RU, without an e-mail.
  expect(calls.prepares).toEqual([{ language: "ru", reopen: false, delivery: "manual" }]);
  expect(calls.sends).toEqual([]);
  const url = "https://console.gmed.example/payer#prepared-token-1";
  const messages = invitationMessages(url);
  await expect(dialog).toContainText("viktor.zahler@example.com");
  await expect(dialog.getByRole("textbox", { name: "Link", exact: true })).toHaveValue(url);
  const languages = dialog.getByRole("group", { name: "Sprache der Nachricht" });
  await expect(languages.getByRole("button", { name: "RU", exact: true })).toHaveAttribute("aria-pressed", "true");
  // No Ukrainian (owner 2026-12-09, QA T9-15).
  await expect(languages.getByRole("button", { name: "UA", exact: true })).toHaveCount(0);
  await expect(dialog).toContainText(messages.ru.split("\n")[1]);
  // The panel behind says the link is ready, not sent; nobody informed the payer yet.
  // While the modal Zahler-Link dialog is open, Base UI hides the background wizard from ARIA roles, so locate the panel by testid.
  const panelBehind = page.getByTestId("lead-payer-link");
  const badge = panelBehind.getByTestId("lead-payer-link-badge");
  await expect(badge).toHaveAttribute("data-status", "prepared");
  await expect(badge).toHaveText("Link bereit");
  await expect(panelBehind.getByTestId("lead-payer-link-status")).toHaveText("Gültig bis 05.11.2026");
  expect(state.declaration.payer_informed_at).toBeNull();

  await dialog.getByRole("button", { name: "Link kopieren" }).click();
  await expect(dialog.getByRole("status").filter({ hasText: "Kopiert" })).toHaveCount(1);
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(url);
  await languages.getByRole("button", { name: "EN", exact: true }).click();
  await expect(languages.getByRole("button", { name: "EN", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(dialog).toContainText(messages.en.split("\n")[1]);
  await dialog.getByRole("button", { name: "Nachricht kopieren" }).click();
  // The system clipboard of Windows hands line breaks back as CRLF.
  await expect.poll(() => page.evaluate(async () => (await navigator.clipboard.readText()).replace(/\r\n/g, "\n"))).toBe(messages.en);
  await page.screenshot({ path: testInfo.outputPath("lead-payer-link-dialog-de-desktop.png"), animations: "disabled" });

  // The e-mail goes out with the prepared token, in the language chosen in the dialog.
  await dialog.getByRole("button", { name: "Per E-Mail senden" }).click();
  await expect(dialog.getByRole("status").filter({ hasText: "Link gesendet an viktor.zahler@example.com" })).toBeVisible();
  expect(calls.sends).toEqual([{ language: "en", reopen: false, token: "prepared-token-1" }]);
  expect(calls.prepares).toHaveLength(1);
  await expect(badge).toHaveAttribute("data-status", "sent");
  await expect(badge).toHaveText("Gesendet");
  await expect(panelBehind.getByTestId("lead-payer-link-status")).toHaveText(
    "Gesendet am 06.10.2026 13:00 an viktor.zahler@example.com (Intake QA) · gültig bis 05.11.2026",
  );

  await dialog.getByRole("button", { name: "Fertig", exact: true }).click();
  await expect(dialog).toBeHidden();
  // The invitation informed the payer: the declaration is loaded afresh and says so.
  await expect(informed).toBeChecked();
  await expect(panel.getByTestId("lead-payer-link-notice")).toHaveText("Link gesendet an viktor.zahler@example.com");
  await expect(panel.getByRole("button", { name: "Einladung vorbereiten" })).toBeEnabled();
  await expect(panel.getByRole("button", { name: "Link widerrufen" })).toBeVisible();
  await expect(panel.getByTestId("lead-payer-link-ready")).toHaveCount(0);

  // Amounts belong in the cost estimate, not in the payer-link block.
  await expect(panel.getByTestId("lead-payer-estimated-total")).toHaveCount(0);
  expect(calls.estimates).toEqual([]);

  await panel.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-link-sent-de-desktop.png"), animations: "disabled" });
  // On a phone the panel must not widen the wizard.
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => noOverflow(wizard)).toBe(true);
  await expect.poll(() => noOverflow(panel)).toBe(true);
  await panel.scrollIntoViewIfNeeded();
  await expect(panel.getByRole("button", { name: "Einladung vorbereiten" })).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-link-sent-de-mobile.png"), animations: "disabled" });
});

test("after the payer answered, a new link needs 'reopen for correction'", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { panel, calls } = await mount(
    page,
    "de",
    freshState({ link: sentLink({ status: "submitted" }), questionnaire: answeredQuestionnaire(), estimated_total_eur: "12000.00" }),
  );

  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Angaben eingegangen");
  await expect(panel.getByTestId("lead-payer-link-status")).toHaveCount(0);
  await expect(panel.getByTestId("lead-payer-questionnaire-preview")).toContainText("Vom Zahler am 06.10.2026 12:30");
  await expect(panel.getByTestId("lead-payer-estimated-total")).toHaveCount(0);
  const prepare = panel.getByRole("button", { name: "Einladung vorbereiten" });
  await expect(prepare).toBeDisabled();
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveText(
    "Die Angaben sind eingegangen: Für einen neuen Link „Zur Korrektur öffnen“ wählen",
  );
  const reopen = panel.getByRole("checkbox", { name: "Zur Korrektur öffnen" });
  await reopen.check();
  await expect(prepare).toBeEnabled();
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveCount(0);
  // A new link replaces the current one: asked first.
  await prepare.click();
  const question = page.getByTestId("lead-payer-link-resend-dialog");
  await question.getByRole("button", { name: "Vorbereiten", exact: true }).click();
  await expect(question).toBeHidden();
  expect(calls.prepares).toEqual([{ language: "de", reopen: true, delivery: "manual" }]);
  // The link of the payer is in German: so is the message.
  const dialog = page.getByRole("dialog", { name: "Zahler-Link", exact: true });
  await expect(dialog.getByRole("button", { name: "DE", exact: true })).toHaveAttribute("aria-pressed", "true");
  await dialog.getByRole("button", { name: "Fertig", exact: true }).click();
  await expect(dialog).toBeHidden();
  expect(calls.sends).toEqual([]);
  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Link bereit");
  await expect(panel.getByRole("checkbox", { name: "Zur Korrektur öffnen" })).toHaveCount(0);
});

test("a new invitation replaces the current link only after the question", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard, panel, calls } = await mount(
    page,
    "de",
    freshState({ link: sentLink({ id: "payer-link-0", status: "verified", opened_at: "2026-10-06T10:05:00Z", verified_at: "2026-10-06T10:06:00Z" }) }),
  );
  const prepare = panel.getByRole("button", { name: "Einladung vorbereiten" });
  await expect(prepare).toBeEnabled();
  await prepare.click();
  const question = page.getByTestId("lead-payer-link-resend-dialog");
  await expect(question).toBeVisible();
  await expect(question).toContainText("Neuen Link vorbereiten?");
  await expect(question).toContainText("Der vorherige Link wird ungültig.");
  await question.getByRole("button", { name: "Abbrechen", exact: true }).click();
  await expect(question).toBeHidden();
  expect(calls.prepares).toEqual([]);
  await expect(wizard).toBeVisible();

  await prepare.click();
  await question.getByRole("button", { name: "Vorbereiten", exact: true }).click();
  await expect(question).toBeHidden();
  const dialog = page.getByRole("dialog", { name: "Zahler-Link", exact: true });
  await expect(dialog).toBeVisible();
  expect(calls.prepares).toEqual([{ language: "de", reopen: false, delivery: "manual" }]);
  await dialog.getByRole("button", { name: "Fertig", exact: true }).click();
  await expect(dialog).toBeHidden();
  // A prepared link is a live link too: the next invitation asks again.
  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Link bereit");
  await prepare.click();
  await expect(question).toBeVisible();
  await question.getByRole("button", { name: "Abbrechen", exact: true }).click();
  expect(calls.prepares).toHaveLength(1);
});

test("a prepared link replaced meanwhile is not mailed: the dialog closes and says to prepare a new one", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { panel, calls, state } = await mount(page, "de", freshState());
  await panel.getByRole("button", { name: "Einladung vorbereiten" }).click();
  const dialog = page.getByRole("dialog", { name: "Zahler-Link", exact: true });
  await expect(dialog).toBeVisible();

  // Someone else prepares another link for the lead while this dialog is open.
  state.token = "prepared-token-elsewhere";
  state.link = { ...state.link, link: preparedLink({ id: "payer-link-elsewhere" }) };
  await dialog.getByRole("button", { name: "Per E-Mail senden" }).click();
  await expect.poll(() => calls.sends.length).toBe(1);
  expect(calls.sends[0]).toMatchObject({ token: "prepared-token-1", reopen: false });
  // The reload shows the other link: the old token is gone with the dialog.
  await expect(dialog).toBeHidden();
  await expect(panel).toContainText("Der Link ist nicht mehr gültig. Schließen Sie das Fenster und bereiten Sie einen neuen Link vor.");
  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Link bereit");
  await expect(panel.getByTestId("lead-payer-link-notice")).toHaveCount(0);
});

test("staff revoke a link only after the confirmation", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard, panel, calls } = await mount(page, "ru", freshState({ link: sentLink({ status: "opened", opened_at: "2026-10-06T10:05:00Z" }) }));

  await expect(panel.getByTestId("lead-payer-link-status")).toHaveText(
    "Открыта 06.10.2026 12:05 · отправлена 06.10.2026 12:00 на viktor.zahler@example.com (Intake QA) · действует до 05.11.2026",
  );
  const revoke = panel.getByRole("button", { name: "Отозвать ссылку" });
  // The app's own dialog asks (no browser confirm(), which a browser may suppress).
  let nativeDialogs = 0;
  page.on("dialog", (dialog) => {
    nativeDialogs += 1;
    void dialog.dismiss();
  });
  await revoke.click();
  const question = page.getByTestId("lead-payer-link-revoke-dialog");
  await expect(question).toBeVisible();
  await expect(question).toContainText("Отозвать ссылку плательщика?");
  await expect(question).toContainText("Открыть её больше будет нельзя.");
  await question.getByRole("button", { name: "Отмена", exact: true }).click();
  await expect(question).toBeHidden();
  expect(calls.revokes).toBe(0);
  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Открыта");
  // Cancelling the question leaves the wizard open.
  await expect(wizard).toBeVisible();

  await revoke.click();
  await question.getByRole("button", { name: "Отозвать ссылку", exact: true }).click();
  await expect(question).toBeHidden();
  await expect(panel.getByTestId("lead-payer-link-notice")).toHaveText("Ссылка отозвана");
  expect(nativeDialogs).toBe(0);
  expect(calls.revokes).toBe(1);
  await expect(panel.getByTestId("lead-payer-link-badge")).toHaveText("Отозвана");
  await expect(panel.getByTestId("lead-payer-link-status")).toContainText("Отозвана 06.10.2026 13:30 — отозвана сотрудником");
  // An ended link: prepare a new one, nothing to revoke.
  await expect(panel.getByRole("button", { name: "Подготовить приглашение" })).toBeEnabled();
  await expect(revoke).toHaveCount(0);
});

test("a blocked link names the reason", async ({ page }) => {
  // Like the server: a blocked reason allows neither sending nor preparing.
  const { panel, calls } = await mount(
    page,
    "de",
    freshState({ can_send: false, can_prepare: false, blocked_reason: "request_not_submitted" }),
  );
  const prepare = panel.getByRole("button", { name: "Einladung vorbereiten" });
  await expect(prepare).toBeDisabled();
  await expect(prepare).not.toHaveAttribute("data-highlight", "true");
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveText(
    "Der Patient muss die aktuelle Anfrage im Portal absenden. Nach einer Änderung des Zahlers oder Einverständnisses ist ein erneutes Absenden erforderlich",
  );
  await expect(panel.getByTestId("lead-payer-link-ready")).toHaveCount(0);
  expect(calls.prepares).toEqual([]);
  expect(calls.sends).toEqual([]);
});

test("without e-mail sending set up the invitation is prepared for copying, not mailed", async ({ page }) => {
  // Like the server: without e-mail sending `can_send` is false; preparing needs only the console address.
  const { panel, calls } = await mount(page, "de", freshState({ can_send: false, mail_available: false }));
  const prepare = panel.getByRole("button", { name: "Einladung vorbereiten" });
  await expect(prepare).toBeEnabled();
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveCount(0);
  await prepare.click();
  const dialog = page.getByRole("dialog", { name: "Zahler-Link", exact: true });
  await expect(dialog.getByRole("button", { name: "Per E-Mail senden" })).toBeDisabled();
  await expect(dialog).toContainText("E-Mail-Versand ist derzeit nicht verfügbar. Sie können die Nachricht kopieren.");
  await expect(dialog.getByRole("button", { name: "Nachricht kopieren" })).toBeEnabled();
  await expect(dialog.getByRole("button", { name: "Link kopieren" })).toBeEnabled();
  expect(calls.prepares).toHaveLength(1);
  expect(calls.sends).toEqual([]);
});

test("without the right to prepare the button stays off", async ({ page }) => {
  // No blocked reason, but the server allows no preparation (e.g. no console address configured).
  const { panel } = await mount(page, "de", freshState({ can_prepare: false }));
  await expect(panel.getByRole("button", { name: "Einladung vorbereiten" })).toBeDisabled();
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveText("Der Link kann derzeit nicht gesendet werden");
  await expect(panel.getByTestId("lead-payer-link-ready")).toHaveCount(0);
});

test("a paying parent with a cabinet login gets a note, no link", async ({ page }) => {
  const { panel } = await mount(page, "ru", freshState({ mode: "cabinet", can_send: false, blocked_reason: "payer_has_cabinet_login" }));
  await expect(panel.getByTestId("lead-payer-link-cabinet")).toHaveText(
    "Плательщик — родитель с доступом в кабинет: анкета в его кабинете",
  );
  await expect(panel.getByRole("button", { name: "Подготовить приглашение" })).toHaveCount(0);
  await expect(panel.getByTestId("lead-payer-link-blocked")).toHaveCount(0);
  await expect(panel.getByTestId("lead-payer-estimated-total")).toHaveCount(0);
});

test("the payer's answers stand after invoice and payment: a PEP in amber, level 2 without proof", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard } = await mount(
    page,
    "de",
    freshState({ link: sentLink({ status: "submitted" }), questionnaire: answeredQuestionnaire(), estimated_total_eur: "12000.00" }),
    { payer_link: { mode: "link", status: "submitted", sent_at: "2026-10-06T10:00:00Z", submitted_at: "2026-10-06T10:30:00Z", check_level: 2 } },
  );
  const block = wizard.getByTestId("lead-gwg-statements");
  await block.getByRole("button", { name: "Patientenangaben ausklappen" }).click();
  const group = block.getByTestId("lead-gwg-payer");

  await expect(group).toContainText("Angaben des Zahlers");
  await expect(group.getByTestId("lead-gwg-payer-badge")).toHaveText("vom Zahler am 06.10.2026 12:30");
  // Section 8 is the payer's: the line says when, the rows follow.
  const billing = block.getByTestId("lead-gwg-billing");
  await expect(billing.getByTestId("lead-gwg-billing-by-payer")).toHaveText("Zahlungsweg: angegeben vom Zahler am 06.10.2026 12:30");
  await expect(billing.getByTestId("lead-gwg-billing-payment_method")).toContainText("Überweisung");
  // After invoice and payment, before the lead's own legal questions.
  // Polled: the wizard may still be laying out the blocks around it.
  await expect
    .poll(async () => {
      const billingBox = await billing.boundingBox();
      const groupBox = await group.boundingBox();
      const legalBox = await block.getByTestId("lead-gwg-answer-pep_self").boundingBox();
      if (!billingBox || !groupBox || !legalBox) return false;
      return billingBox.y + billingBox.height <= groupBox.y && groupBox.y + groupBox.height <= legalBox.y;
    })
    .toBe(true);

  for (const text of ["Viktor Zahler", "Herr", "02.03.1970", "Wien, Österreich", "Musterweg 1, 1010 Wien, Österreich", "Reisepass", "P1234567", "Elternteil", "Ingenieur"]) {
    await expect(group).toContainText(text);
  }
  await expect(group.getByTestId("lead-gwg-payer-email")).toContainText("viktor.zahler@example.com · bestätigt am 06.10.2026 12:05");
  await expect(group.getByTestId("lead-gwg-payer-identity_documents")).toContainText("viktor-pass.pdf06.10.2026"); // upload date as a chip (57309ea3)
  await expect(group.getByTestId("lead-gwg-payer-funds_sources")).toContainText("Gehalt / nichtselbständige Arbeit, Ersparnisse");
  const pep = group.getByTestId("lead-gwg-payer-answer-pep_self");
  await expect(pep).toHaveAttribute("data-warning", "true");
  await expect(pep).toContainText("Bürgermeister 2019–2024");
  await expect(group.getByTestId("lead-gwg-payer-answer-pep_related")).not.toHaveAttribute("data-warning", "true");
  await expect(group.getByTestId("lead-gwg-payer-check-level")).toHaveText(
    "Prüfstufe: 2 — Staatsangehörigkeit des Zahlers auf der Blacklist",
  );
  const missingProof = group.getByTestId("lead-payer-funds-proof-missing");
  await expect(missingProof).toHaveText("Prüfstufe 2: Der Nachweis der Herkunft der Mittel fehlt noch");
  await expect(missingProof).toHaveClass(/bg-amber-50/);
  await expect(missingProof).toHaveClass(/text-amber-900/);
  await expect(group.getByTestId("lead-gwg-payer-privacy")).toHaveText(
    "Datenschutzhinweis bestätigt am 06.10.2026 12:06 · Version payer-privacy-2026-10-06 · IP 203.0.113.7 · Kontaktwege: E-Mail",
  );
  // Read-only.
  await expect(group.locator("input, textarea, select, button")).toHaveCount(0);

  await group.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-answers-de-desktop.png"), animations: "disabled" });
  await page.setViewportSize({ width: 390, height: 844 });
  // Polled: the narrower layout settles a moment after the resize.
  await expect.poll(() => noOverflow(wizard)).toBe(true);
  await expect.poll(() => noOverflow(group)).toBe(true);
  await group.scrollIntoViewIfNeeded();
  await expect(missingProof).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-answers-de-mobile.png"), animations: "disabled" });
});

test("the enhanced check follows the server's rule: a black-list citizenship requires it, a PEP is a hint", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard } = await mount(
    page,
    "de",
    freshState({ link: sentLink({ status: "submitted" }), questionnaire: answeredQuestionnaire() }),
    {},
    {
      enhancedCheck: { required: true, reasons: ["payer_citizenship_blacklist", "sanctions_review_pending"], countries: ["IR"] },
      wizardState: { aml_enhanced_due_diligence: { pepContractPartner: true } },
    },
  );
  const section = wizard.getByTestId("lead-wizard-enhanced-check-section");
  await expect(section).toHaveAttribute("data-required", "true");
  await expect(section.getByTestId("lead-wizard-enhanced-check-status").getByText("Nach GMED-Regel erforderlich", { exact: true })).toBeVisible();
  await expect(section).toContainText("Staatsangehörigkeit des Zahlers auf der Blacklist (Iran)");
  const hints = section.getByTestId("lead-wizard-enhanced-check-hint");
  await expect(hints).toHaveText([
    "möglicher Sanktionstreffer wartet auf die Entscheidung",
    "PEP: nach GMED-Regel (Orientierung § 15 GwG) ist in der Regel eine verstärkte Prüfung erforderlich – Entscheidung des Mitarbeiters",
  ]);
  // The documents step names the missing document as long as the rule requires it.
  await section.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("lead-enhanced-check-required-de-desktop.png"), animations: "disabled" });

  // The sheet opens from the section and says why.
  await section.getByRole("button", { name: "Prüfung ausfüllen" }).click();
  const sheet = page.getByTestId("lead-aml-sheet-requirement");
  await expect(sheet).toContainText("Nach GMED-Regel erforderlich");
  await expect(page.getByRole("dialog").filter({ has: sheet })).toContainText("Verstärkte AML-Prüfung (Orientierung § 15 GwG)");
  await expect(sheet).toContainText("Staatsangehörigkeit des Zahlers auf der Blacklist (Iran)");
});

test("a PEP alone leaves the enhanced check voluntary", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard } = await mount(
    page,
    "ru",
    freshState(),
    {},
    {
      enhancedCheck: { required: false, reasons: [], countries: [] },
      wizardState: { aml_enhanced_due_diligence: { pepContractPartner: true } },
    },
  );
  const section = wizard.getByTestId("lead-wizard-enhanced-check-section");
  await expect(section).toHaveAttribute("data-required", "false");
  await expect(section.getByTestId("lead-wizard-enhanced-check-status")).toContainText("Добровольная проверка");
  await expect(section.getByTestId("lead-wizard-enhanced-check-hint")).toHaveText(
    "PEP: по правилу GMED (ориентир § 15 GwG) обычно требуется усиленная проверка — решение за сотрудником",
  );
  // Staff may still carry it out: the sheet opens as a voluntary check.
  await section.getByRole("button", { name: "Заполнить проверку" }).click();
  await expect(page.getByTestId("lead-aml-sheet-requirement")).toContainText("Добровольная проверка");
});

test("staff enter and correct the payer's payment route; the source is shown", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard, calls } = await mount(page, "ru", freshState());
  const block = wizard.locator("#lead-wizard-payer-declaration").getByTestId("lead-payer-payment-route");
  await expect(block).toContainText("Способ оплаты плательщика");
  await expect(block.getByTestId("lead-payer-route-source")).toHaveCount(0);
  const save = block.getByRole("button", { name: "Сохранить способ оплаты", exact: true });
  await expect(save).toBeDisabled();

  // A bank transfer asks the account.
  await block.getByRole("combobox", { name: "Способ оплаты", exact: true }).click();
  await page.getByRole("option", { name: "Банковский перевод", exact: true }).click();
  await block.getByRole("combobox", { name: "Страна счёта", exact: true }).click();
  await page.getByRole("option", { name: "Австрия", exact: true }).click();
  await block.getByLabel("Владелец счёта").fill("Viktor Zahler");
  await save.click();
  await expect(block.getByRole("status")).toHaveText("Способ оплаты сохранён");
  expect(calls.routes).toEqual([{ payment_method: "bank_transfer", account_country: "AT", account_holder: "Viktor Zahler" }]);
  await expect(block.getByTestId("lead-payer-route-source")).toHaveText("внесено сотрудником");
  await expect(save).toBeDisabled();

  // Cash: the account goes, as on the server.
  await block.getByRole("combobox", { name: "Способ оплаты", exact: true }).click();
  await page.getByRole("option", { name: "Наличные", exact: true }).click();
  await expect(block.getByLabel("Владелец счёта")).toHaveCount(0);
  await save.click();
  await expect.poll(() => calls.routes.length).toBe(2);
  expect(calls.routes[1]).toEqual({ payment_method: "cash", account_country: null, account_holder: null });
  await block.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("lead-payer-payment-route-ru-desktop.png"), animations: "disabled" });

  // On a phone the block must not widen the wizard.
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => noOverflow(wizard)).toBe(true);
  await expect.poll(() => noOverflow(block)).toBe(true);
});

// Owner 2026-11-21: the payer's link asks for the copy only; staff enter the document's data.
test("staff enter the payer's document data from the copy after the payer answered", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { panel, calls } = await mount(
    page,
    "ru",
    freshState({
      link: sentLink({ status: "submitted" }),
      questionnaire: answeredQuestionnaire({
        answers: {
          ...(answeredQuestionnaire().answers as Record<string, unknown>),
          id_document_type: null,
          id_document_number: null,
          id_issuing_authority: null,
          id_issuing_country: null,
          id_issued_on: null,
          id_valid_until: null,
        },
      }),
    }),
  );
  const card = panel.getByTestId("lead-payer-id-data-card");
  await expect(card).toContainText("Документ плательщика");
  await expect(card).toContainText("Страна выдачи");
  await expect(card).not.toContainText(/выставк/i);
  // The copy the payer uploaded can be read here.
  await expect(card.getByTestId("lead-payer-id-data-recognition-run")).toBeVisible();
  await card.getByRole("textbox", { name: /Номер/ }).fill("P1234567");
  await card.getByRole("textbox", { name: /Кем выдан/ }).click();
  await expect.poll(() => calls.idData.at(-1)?.id_document_number).toBe("P1234567");
});
