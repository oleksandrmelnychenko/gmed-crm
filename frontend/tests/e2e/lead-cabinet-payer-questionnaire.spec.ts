import { expect, test, type Locator, type Page } from "@playwright/test";
import { startClockAt } from "./helpers";

// Lead cabinet, the paying parent's own questionnaire (contract phase 3a,
// 5.2): the parent who pays for the child answers the payer-only questions
// in the cabinet — the payer notice first — and sends them on their own.
// Mocked API that behaves like the contract, synthetic data.

const LEAD = "lead-1";

/** The keys the paying parent may write (contract 5.2). */
const WRITABLE = [
  "salutation",
  "former_names",
  "habitual_residence_country",
  "language",
  "occupation",
  "funds_sources",
  "funds_description",
  "pep_self",
  "pep_self_details",
  "pep_related",
  "pep_related_details",
  "high_risk_country",
  "high_risk_country_code",
  "sanctions_links",
  "sanctions_links_details",
];

const LEGAL: Array<[string, string]> = [
  ["pep_self", "pep_self_details"],
  ["pep_related", "pep_related_details"],
  ["sanctions_links", "sanctions_links_details"],
];

type Questionnaire = {
  state: string;
  email: string;
  privacy: { acknowledged_at: string | null; text_version: string; contact_channels: string[] };
  answers: Record<string, unknown>;
  payment_route: { asked: boolean };
  identity_documents: unknown[];
  funds_proof_documents: Array<Record<string, unknown>>;
  funds_proof_required: boolean;
  missing_for_submit: string[];
  declared_correct_at: string | null;
  submitted_at: string | null;
};

function questionnaire(): Questionnaire {
  return {
    state: "draft",
    email: "anna.muster@example.com",
    privacy: { acknowledged_at: null, text_version: "payer-privacy-2026-10-06", contact_channels: [] },
    answers: {
      salutation: null,
      first_name: "Anna",
      last_name: "Muster",
      former_names: null,
      habitual_residence_country: null,
      language: null,
      occupation: null,
      funds_sources: [],
      funds_description: null,
      pep_self: null,
      pep_self_details: null,
      pep_related: null,
      pep_related_details: null,
      high_risk_country: null,
      high_risk_country_code: null,
      sanctions_links: null,
      sanctions_links_details: null,
    },
    payment_route: { asked: false },
    identity_documents: [],
    funds_proof_documents: [],
    funds_proof_required: false,
    missing_for_submit: [],
    declared_correct_at: null,
    submitted_at: null,
  };
}

/** A child's request in a parent's login; the parent answered "I pay (as a parent)". */
function childRequest(options: { paying: boolean }) {
  return {
    lead_id: LEAD,
    access_kind: "guardian",
    created_at: "2026-10-05T08:00:00Z",
    personal_data: {
      first_name: "Mia",
      middle_name: null,
      last_name: "Muster",
      date_of_birth: "2015-06-01",
      legal_sex: "female",
      citizenships: ["DE"],
      street_address: "Musterstraße 1",
      zip_code: "10115",
      city: "Berlin",
      country: "DE",
      phone: null,
      primary_language: "de",
      has_insurance: false,
      insurance_type: "self_pay",
      insurance_provider: null,
      insurance_number: null,
      insurance_covers_germany: null,
    },
    // The request itself is complete: the payer's questions are not part of it.
    progress: { filled: 12, total: 12, missing_for_submit: [] as string[] },
    payer: {
      payer_kind: "third_party",
      payer_type: "person",
      organisation_name: null,
      first_name: options.paying ? "Anna" : "Ben",
      last_name: "Muster",
      date_of_birth: options.paying ? "1985-04-12" : "1983-02-01",
      street: null,
      zip: null,
      city: null,
      country: null,
      citizenships: ["DE"],
      relationship: null,
      relationship_kind: "parent",
      email: null,
      phone: null,
      acts_on_own_account: true,
      beneficial_owner: null,
      contact_consent_at: "2026-10-05T09:16:00Z",
    },
    payer_self_template: { first_name: "Anna", last_name: "Muster", date_of_birth: "1985-04-12", email: "anna.muster@example.com", phone: null },
    identification: {
      salutation: null,
      former_names: null,
      birth_place: "Berlin",
      birth_country: "DE",
      habitual_residence_country: null,
      contact_channels: ["email"],
      id_document_type: "passport",
      id_document_number: "C01X00T47",
      id_issuing_authority: "Bürgeramt Mitte",
      id_issuing_country: "DE",
      id_issued_on: null,
      id_valid_until: "2031-03-04",
      pep_self: false,
      pep_self_details: null,
      pep_related: false,
      pep_related_details: null,
      high_risk_country: false,
      high_risk_country_code: null,
      sanctions_links: false,
      sanctions_links_details: null,
      payment_background: null,
      declared_correct_at: null,
    },
    identity_documents: [],
    billing: {
      invoice_to: "payer",
      invoice_name: null,
      invoice_street: null,
      invoice_zip: null,
      invoice_city: null,
      invoice_country: null,
      invoice_email: null,
      payer_declared: true,
      payment_route_by: options.paying ? "guardian" : "payer",
      payment_method: options.paying ? "bank_transfer" : null,
      payment_method_details: null,
      account_country: options.paying ? "DE" : null,
      account_holder: options.paying ? "Anna Muster" : null,
      bank_name: options.paying ? "Musterbank" : null,
      via_third_party: options.paying ? false : null,
      via_third_party_details: null,
      account_holder_suggestion: options.paying ? "Anna Muster" : null,
    },
    payer_questionnaire: options.paying ? { available: true, submitted_at: null, missing_count: 7 } : null,
    minor: true,
    documents: [],
    max_documents: 30,
    consents: {
      health_data_processing: { type: "health_data_processing", version: "2026-10-03", texts: { de: "Ich willige ein …" }, given_at: null },
      lead_inquiry_processing: {
        type: "lead_inquiry_processing",
        version: "2026-10-03",
        texts: { de: "Ich bin einverstanden, dass meine Angaben zur Bearbeitung meiner Anfrage verarbeitet werden." },
        given_at: "2026-10-05T09:15:00Z",
      },
    },
    submitted_at: null,
    changed_since_submit: false,
    retention_deadline_at: "2026-10-19T08:00:00Z",
  };
}

/**
 * Like the server (contract 3.5, D4, owner rule 2026-10-07): level 2 — the
 * enhanced check — needs a proof of funds; here a habitual residence on the
 * black list triggers it. A PEP does not.
 */
function recompute(value: Questionnaire, representativeMissing: string[]) {
  const answers = value.answers;
  const missing: string[] = [];
  if (!value.privacy.acknowledged_at) missing.push("privacy_ack");
  missing.push(...representativeMissing);
  if (!answers.occupation) missing.push("occupation");
  const sources = answers.funds_sources as string[];
  if (sources.length === 0) missing.push("funds_sources");
  if (sources.includes("other") && !answers.funds_description) missing.push("funds_description");
  value.funds_proof_required = ["KP", "IR", "MM"].includes(String(answers.habitual_residence_country ?? ""));
  if (value.funds_proof_required && value.funds_proof_documents.length === 0) missing.push("funds_proof_upload");
  for (const [question, details] of LEGAL) {
    if (answers[question] == null) missing.push(question);
    else if (answers[question] === true && !answers[details]) missing.push(details);
  }
  value.missing_for_submit = missing;
}

type SetupOptions = {
  ready?: boolean;
  afterAnswersWrite?: (answers: Record<string, unknown>, patch: Record<string, unknown>) => Promise<void> | void;
  beforeUpload?: (count: number) => Promise<void> | void;
  writeFailure?: { status: number | null };
  paying?: boolean;
  adult?: boolean;
  representativeMissing?: string[];
  /** The questionnaire was sent before (with complete answers). */
  submitted?: boolean;
  /** Phase 3b, 4.4: the signature package in the request's short form; left out, the key is absent. */
  summarySignature?: Record<string, unknown> | null;
  /** The same in the questionnaire object; changeable later through `state.questionnaireSignature`. */
  questionnaireSignature?: Record<string, unknown> | null;
};

async function setup(page: Page, options: SetupOptions = {}) {
  await startClockAt(page);
  const paying = options.paying ?? true;
  const request = childRequest({ paying }) as Record<string, unknown>;
  // A server that knows the consent to pass the cost estimate on (phase 3b, 11.2): never asked of the paying parent.
  Object.assign(request.payer as Record<string, unknown>, { cost_estimate_consent_at: null });
  if (paying && options.summarySignature !== undefined) {
    request.payer_questionnaire = { ...(request.payer_questionnaire as Record<string, unknown>), signature_package: options.summarySignature };
  }
  if (options.adult) {
    Object.assign(request, {
      access_kind: "self",
      minor: false,
      payer: { ...(request.payer as Record<string, unknown>), payer_kind: "self", first_name: null, last_name: null },
      payer_self_template: null,
      payer_questionnaire: null,
      billing: { ...(request.billing as Record<string, unknown>), invoice_to: "self", payer_declared: false, payment_route_by: "patient" },
    });
  }
  const representativeMissing = options.representativeMissing ?? [];
  const state = {
    questionnaire: questionnaire(),
    questionnaireSignature: options.questionnaireSignature as Record<string, unknown> | null | undefined,
  };
  if (options.submitted || options.ready) {
    Object.assign(state.questionnaire.privacy, { acknowledged_at: "2026-10-06T10:00:00Z", contact_channels: ["email"] });
    Object.assign(state.questionnaire.answers, {
      occupation: "Ingenieurin",
      funds_sources: ["employment"],
      pep_self: false,
      pep_related: false,
      high_risk_country: false,
      sanctions_links: false,
    });
    if (options.submitted) {
      Object.assign(state.questionnaire, { state: "submitted", declared_correct_at: "2026-10-06T10:30:00Z", submitted_at: "2026-10-06T10:30:00Z" });
      request.payer_questionnaire = { ...(request.payer_questionnaire as Record<string, unknown>), submitted_at: "2026-10-06T10:30:00Z", missing_count: 0 };
    }
  }
  recompute(state.questionnaire, representativeMissing);
  const calls = {
    patches: [] as Record<string, unknown>[],
    consents: [] as Record<string, unknown>[],
    uploads: 0,
    withdrawals: [] as string[],
    submits: [] as unknown[],
    loads: 0,
    other: [] as string[],
  };
  const answer = () => {
    recompute(state.questionnaire, representativeMissing);
    return state.questionnaireSignature === undefined
      ? state.questionnaire
      : { ...state.questionnaire, signature_package: state.questionnaireSignature };
  };
  const refuse = (status: number, code: string, field?: string) => ({ status, json: { code, message: code, ...(field ? { field } : {}) } });

  await page.addInitScript(() => {
    localStorage.setItem("gmed_lang", "de");
    localStorage.setItem("gmed_access_token", "lead-cabinet-payer-token");
  });
  await page.routeWebSocket("**/api/**", (socket) => socket.close());
  await page.route("**/api/v1/**", async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname.replace("/api/v1", "");
    const method = req.method();
    const base = `/me/lead-requests/${LEAD}`;
    const own = `${base}/payer-questionnaire`;

    if (path === "/me") {
      return route.fulfill({
        json: {
          id: "parent-user",
          email: "anna.muster@example.com",
          name: "Anna Muster",
          role: "patient",
          capabilities: [],
          created_at: "2026-10-05T08:00:00Z",
          preferred_language: "de",
          password_change_required: false,
          portal_mode: "lead",
          lead_portal: { requests: 1 },
        },
      });
    }
    if (path === "/me/lead-requests") {
      return route.fulfill({ json: { requests: [request] } });
    }
    if (path === own && method === "GET") {
      calls.loads += 1;
      // Only the paying parent has the questionnaire (contract 5.2).
      if (!paying || options.adult) return route.fulfill(refuse(404, "not_found"));
      return route.fulfill({ json: answer() });
    }
    if (path === own && method === "POST") {
      const patch = req.postDataJSON() as Record<string, unknown>;
      calls.patches.push(patch);
      if (!state.questionnaire.privacy.acknowledged_at) return route.fulfill(refuse(403, "payer_consent_required"));
      if (state.questionnaire.submitted_at) return route.fulfill(refuse(409, "payer_submitted"));
      if (options.writeFailure?.status && "occupation" in patch) {
        return route.fulfill(refuse(options.writeFailure.status, options.writeFailure.status === 422 ? "invalid_field" : "unavailable", "occupation"));
      }
      const unknown = Object.keys(patch).find((key) => !WRITABLE.includes(key));
      if (unknown) return route.fulfill(refuse(422, "invalid_field", unknown));
      Object.assign(state.questionnaire.answers, patch);
      for (const [question, details] of LEGAL) {
        if (state.questionnaire.answers[question] !== true) state.questionnaire.answers[details] = null;
      }
      await options.afterAnswersWrite?.(state.questionnaire.answers, patch);
      return route.fulfill({ json: answer() });
    }
    if (path === `${own}/consent` && method === "POST") {
      const body = req.postDataJSON() as { acknowledged: boolean; contact_channels: string[] };
      calls.consents.push(body);
      state.questionnaire.privacy.acknowledged_at ??= "2026-10-06T10:00:00Z";
      state.questionnaire.privacy.contact_channels = body.contact_channels;
      return route.fulfill({ json: answer() });
    }
    if (path === `${own}/funds-proof` && method === "POST") {
      calls.uploads += 1;
      if (!state.questionnaire.privacy.acknowledged_at) return route.fulfill(refuse(403, "payer_consent_required"));
      if (state.questionnaire.state === "submitted") return route.fulfill(refuse(409, "payer_submitted"));
      await options.beforeUpload?.(calls.uploads);
      state.questionnaire.funds_proof_documents.push({
        id: `proof-${calls.uploads}`,
        file_name: "kontoauszug.pdf",
        size_bytes: 2048,
        mime_type: "application/pdf",
        uploaded_at: "2026-10-06T10:20:00Z",
        reviewed: false,
        can_delete: true,
      });
      return route.fulfill({ status: 201, json: answer() });
    }
    if (path === `${own}/submit` && method === "POST") {
      const body = req.postDataJSON() as Record<string, unknown>;
      calls.submits.push(body);
      const current = answer();
      if (current.missing_for_submit.length > 0) {
        return route.fulfill({ status: 422, json: { code: "questionnaire_incomplete", message: "incomplete", missing: current.missing_for_submit } });
      }
      if (body.declared_correct !== true) return route.fulfill(refuse(422, "declaration_required"));
      Object.assign(state.questionnaire, { state: "submitted", declared_correct_at: "2026-10-06T10:30:00Z", submitted_at: "2026-10-06T10:30:00Z" });
      return route.fulfill({ json: answer() });
    }
    if (path.startsWith(`${base}/documents/`) && method === "DELETE") {
      const id = path.split("/").at(-1) ?? "";
      calls.withdrawals.push(id);
      state.questionnaire.funds_proof_documents = state.questionnaire.funds_proof_documents.filter((document) => document.id !== id);
      return route.fulfill({ json: request });
    }
    if (path.startsWith(`${base}/`) && method === "POST") {
      // The other parts of the request are complete: nothing of them is expected here.
      calls.other.push(path);
      return route.fulfill({ json: request });
    }
    if (path === "/me/profile") {
      return route.fulfill({ json: { id: "parent-user", email: "anna.muster@example.com", name: "Anna Muster", role: "patient", phone: null, preferred_language: "de" } });
    }
    if (path.startsWith("/me/") || path.startsWith("/notifications")) {
      return route.fulfill({ status: 403, json: { error: "Forbidden", code: "lead_portal_only", message: "Lead portal only" } });
    }
    return route.fulfill({ json: [] });
  });
  return { calls, state };
}

/** Picks an option of one of the cabinet's selects (a searchable combobox). */
async function choose(page: Page, select: Locator, option: string) {
  await select.click();
  await page.getByRole("option", { name: option, exact: true }).click();
  await expect(page.getByRole("option")).toHaveCount(0);
}

const overflow = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

const TITLE = "Angaben als zahlende Person";

/** Opens a step of the cabinet by its tab. */
const step = (page: Page, id: string) => page.locator(`[data-step="${id}"]`).dispatchEvent("click");

test("paying-parent recheck: a queued edit keeps the server's corrected untouched answers", async ({ page }) => {
  let release = () => {};
  const response = new Promise<void>((resolve) => { release = resolve; });
  const { state, calls } = await setup(page, { ready: true, afterAnswersWrite: async (answers, patch) => {
    if (patch.occupation === "Neue Tätigkeit") {
      answers.former_names = "Frueherer Name";
      await response;
    }
  } });
  await page.goto("/");
  await step(page, "billing");
  const section = page.getByTestId("lead-request-payer-questionnaire");
  await section.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ }).fill("Neue Tätigkeit");
  await expect.poll(() => calls.patches.length).toBe(1);
  await section.locator("textarea[id$='funds_description']").fill("Monatliches Gehalt");
  await step(page, "person");
  release();
  await expect.poll(() => state.questionnaire.answers.funds_description).toBe("Monatliches Gehalt");
  expect(calls.patches[1]).toEqual({ funds_description: "Monatliches Gehalt" });
  expect(state.questionnaire.answers.former_names).toBe("Frueherer Name");
});

test("paying-parent recheck: sending locks editing until the pending save has finished", async ({ page }) => {
  let release = () => {};
  const response = new Promise<void>((resolve) => { release = resolve; });
  const { state } = await setup(page, { ready: true, afterAnswersWrite: () => response });
  await page.goto("/");
  await step(page, "billing");
  const section = page.getByTestId("lead-request-payer-questionnaire");
  const occupation = section.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ });
  await occupation.fill("Neue Tätigkeit");
  await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
  await section.getByTestId("lead-request-payer-submit").click();
  await expect(occupation).toBeDisabled();
  release();
  await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
  expect(state.questionnaire.answers.occupation).toBe("Neue Tätigkeit");
});

test("paying-parent recheck: the last answer typed just before sending goes with it", async ({ page }) => {
  const { state, calls } = await setup(page, { ready: true });
  // Only the profession is still missing when the page loads.
  state.questionnaire.answers.occupation = null;
  recompute(state.questionnaire, []);
  expect(state.questionnaire.missing_for_submit).toEqual(["occupation"]);
  await page.goto("/");
  await step(page, "billing");
  const section = page.getByTestId("lead-request-payer-questionnaire");
  await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
  await section.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ }).fill("Ingenieurin");
  // At once, before the autosave delay ran out: one press sends.
  await section.getByTestId("lead-request-payer-submit").click();
  await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
  expect(calls.patches).toEqual([{ occupation: "Ingenieurin" }]);
  expect(calls.submits).toHaveLength(1);
});

test("paying-parent recheck: sending waits for the entire proof upload batch", async ({ page }) => {
  let releaseFirst = () => {};
  let releaseLast = () => {};
  const first = new Promise<void>((resolve) => { releaseFirst = resolve; });
  const last = new Promise<void>((resolve) => { releaseLast = resolve; });
  const { state, calls } = await setup(page, { ready: true, beforeUpload: (count) => count === 1 ? first : count === 3 ? last : undefined });
  await page.goto("/");
  await step(page, "billing");
  const section = page.getByTestId("lead-request-payer-questionnaire");
  await page.locator("#lead-request-payer-funds-proof-files").setInputFiles([1, 2, 3].map((index) => ({
    name: `proof-${index}.pdf`, mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n%%EOF\n"),
  })));
  await expect.poll(() => calls.uploads).toBe(1);
  await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
  const submit = section.getByTestId("lead-request-payer-submit");
  await expect(submit).toBeDisabled();
  releaseFirst();
  await expect.poll(() => calls.uploads).toBe(3);
  await expect(submit).toBeDisabled();
  expect(calls.submits).toEqual([]);
  releaseLast();
  await expect(submit).toBeEnabled();
  expect(state.questionnaire.funds_proof_documents).toHaveLength(3);
  await submit.click();
  await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
});

test("paying-parent recheck: leaving and reopening billing cannot submit between batch files", async ({ page }) => {
  let releaseFirst = () => {};
  let releaseLast = () => {};
  const first = new Promise<void>((resolve) => { releaseFirst = resolve; });
  const last = new Promise<void>((resolve) => { releaseLast = resolve; });
  const { state, calls } = await setup(page, { ready: true, beforeUpload: (count) => count === 1 ? first : count === 3 ? last : undefined });
  await page.goto("/");
  await step(page, "billing");
  await page.locator("#lead-request-payer-funds-proof-files").setInputFiles([1, 2, 3].map((index) => ({
    name: `proof-${index}.pdf`, mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n%%EOF\n"),
  })));
  await expect.poll(() => calls.uploads).toBe(1);
  await step(page, "person");
  await step(page, "billing");
  const section = page.getByTestId("lead-request-payer-questionnaire");
  await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
  await section.getByTestId("lead-request-payer-submit").click();
  releaseFirst();
  await expect.poll(() => calls.uploads).toBe(3);
  expect(calls.submits).toEqual([]);
  expect(state.questionnaire.state).not.toBe("submitted");
  releaseLast();
  await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
  expect(state.questionnaire.funds_proof_documents).toHaveLength(3);
  expect(calls.submits).toHaveLength(1);
});

for (const status of [422, 503]) {
  test(`paying-parent recheck: failed save ${status} cannot submit the old complete answers`, async ({ page }) => {
    const writeFailure = { status: status as number | null };
    const { state, calls } = await setup(page, { ready: true, writeFailure });
    await page.goto("/");
    await step(page, "billing");
    const section = page.getByTestId("lead-request-payer-questionnaire");
    const occupation = section.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ });
    await occupation.fill("Neue Tätigkeit");
    await expect.poll(() => calls.patches.some((patch) => patch.occupation === "Neue Tätigkeit")).toBe(true);
    await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
    await section.getByTestId("lead-request-payer-submit").click();
    await expect(section).toContainText("Nicht gespeichert");
    expect(calls.submits).toEqual([]);
    expect(state.questionnaire.answers.occupation).toBe("Ingenieurin");
    writeFailure.status = null;
    if (status === 422) await occupation.fill("Korrigierte Tätigkeit");
    await section.getByTestId("lead-request-payer-submit").click();
    await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
    expect(state.questionnaire.answers.occupation).toBe(status === 422 ? "Korrigierte Tätigkeit" : "Neue Tätigkeit");
  });
}

test.describe("lead cabinet: the paying parent's questionnaire", () => {
  test("the paying parent acknowledges the notice first, then the answers save on their own and are sent", async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    const { calls } = await setup(page);
    await page.goto("/");
    await step(page, "billing");
    const section = page.getByTestId("lead-request-payer-questionnaire");

    // In step 3 since 2026-10-11 (who pays is part of it), after the answer who pays,
    // the payer's cards and the invoice (owner 2026-10-09).
    await expect(page.getByRole("heading", { name: TITLE, exact: true })).toBeVisible();
    const order = await page.getByTestId("lead-request-step-billing").locator("h3").evaluateAll((titles) => titles.map((title) => title.textContent));
    expect(order).toEqual(["Versicherung des Kindes", "Zahler", "Angaben zur zahlenden Person", "Kontakt", "Wohnort", "Rechnungsempfänger", TITLE, "Zahlungsweg"]);
    await expect(section).toContainText("Name, Anschrift und Ausweis geben Sie im Abschnitt „Gesetzliche Vertreter“ an.");

    // The notice comes first: nothing else is asked before it.
    const notice = section.getByTestId("lead-request-payer-notice");
    await expect(notice).toContainText("Datenschutzhinweis für die zahlende Person");
    await expect(notice).toContainText("Verantwortlich für die Verarbeitung ist GMED.");
    // A voluntary check under GMED's own rules, no legal AML duty (owner 2026-10-22).
    await expect(notice).toContainText("Art. 6 Abs. 1 lit. b und f DSGVO");
    await expect(notice).not.toContainText("GwG");
    await expect(section).not.toContainText("Geldwäschegesetz");
    await expect(notice.getByRole("link", { name: "Datenschutzhinweise" })).toHaveAttribute("href", "/legal?notice=form&lang=de#privacy");
    // The fields are visible from the start, locked until the notice is confirmed, and the hint
    // says why (QA 2026-10-25, R-1: they appeared only after the first click).
    await expect(section.getByTestId("lead-request-payer-notice-first")).toBeVisible();
    await expect(section.getByTestId("lead-request-payer-fields")).toBeVisible();
    await expect(section.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ })).toBeDisabled();
    // The yellow lists only after a press on send (owner 2026-10-09, QA 2026-10-10).
    await expect(section.getByTestId("lead-request-payer-missing-own")).toHaveCount(0);
    // Next to "send": what it still waits for (R-1: a disabled button said nothing).
    await expect(section.getByTestId("lead-request-payer-submit")).toBeEnabled();
    const needs = section.getByTestId("lead-request-payer-send-needs");
    await expect(needs).toContainText("Zum Senden fehlt noch:");
    await expect(needs).toContainText("Bestätigung, dass Ihre Angaben vollständig und richtig sind");
    await page.screenshot({ path: testInfo.outputPath("lead-cabinet-payer-notice-de-desktop.png"), animations: "disabled", fullPage: true });

    await notice.getByRole("checkbox", { name: "E-Mail" }).check();
    await notice.getByRole("checkbox", { name: "Ich habe die Datenschutzhinweise gelesen." }).check();
    await expect.poll(() => calls.consents).toEqual([{ acknowledged: true, contact_channels: ["email"] }]);
    await expect(notice).toContainText("Bestätigt am 06.10.2026 · 12:00");
    await expect(notice.getByRole("checkbox", { name: "Ich habe die Datenschutzhinweise gelesen." })).toBeDisabled();
    const fields = section.getByTestId("lead-request-payer-fields");
    await expect(fields).toBeVisible();
    expect(calls.patches).toEqual([]);

    // Only the payer-only keys, each saved when it changed.
    await expect(fields.getByRole("combobox", { name: "Anrede" })).toHaveCount(0);
    await expect(fields.getByRole("textbox", { name: /Geburtsname/ })).toHaveCount(0);
    await fields.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ }).fill("Ingenieurin");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ occupation: "Ingenieurin" });
    await fields.getByRole("checkbox", { name: "Gehalt / nichtselbständige Arbeit" }).check();
    await fields.getByRole("checkbox", { name: "Sonstiges" }).check();
    await expect.poll(() => calls.patches.at(-1)).toEqual({ funds_sources: ["employment", "other"] });
    await fields.getByRole("textbox", { name: /Beschreibung der Herkunft der Mittel/ }).fill("Gehalt und ein Bausparvertrag");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ funds_description: "Gehalt und ein Bausparvertrag" });
    // Nothing else of the person is asked here.
    for (const label of ["Vorname", "Nachname", "Geburtsdatum", "Dokumentnummer"]) {
      await expect(fields.getByRole("textbox", { name: label, exact: true })).toHaveCount(0);
    }

    // A PEP alone: the proof of funds stays optional (owner rule 2026-10-07).
    const proof = section.getByTestId("lead-request-payer-funds-proof");
    await expect(proof).toContainText("freiwillig");
    const legal = section.getByTestId("lead-request-payer-legal");
    await choose(page, legal.getByRole("combobox", { name: /Üben Sie ein hochrangiges öffentliches Amt aus/ }), "Ja");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ pep_self: true });
    await choose(page, fields.getByRole("combobox", { name: "Anrede" }), "Frau");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ salutation: "ms" });
    await legal.getByRole("textbox", { name: /Amt, Land und Zeitraum/ }).fill("Stadträtin 2020–2024");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ pep_self_details: "Stadträtin 2020–2024" });
    for (const question of [/Ist ein unmittelbares Familienmitglied/, /Bestehen Verbindungen zu Personen/]) {
      await choose(page, legal.getByRole("combobox", { name: question }), "Nein");
    }
    await expect.poll(() => Object.assign({}, ...calls.patches)).toMatchObject({ pep_related: false, sanctions_links: false });
    // No question about a high-risk third country (owner 2026-10-22): GMED checks the country itself.
    await expect(legal.getByTestId("lead-request-payer-legal-high_risk_country")).toHaveCount(0);
    await expect(section).not.toContainText(/Drittstaat|hohem Risiko/);
    expect(calls.patches.some((patch) => "high_risk_country" in patch || "high_risk_country_code" in patch)).toBe(false);
    await expect(proof).not.toHaveAttribute("data-required", "true");
    await expect(proof).toContainText("freiwillig");
    await expect(section.getByTestId("lead-request-payer-missing-own")).toHaveCount(0);

    // A habitual residence on the black list requires the enhanced check: level 2, the proof becomes required.
    await choose(page, section.getByRole("combobox", { name: /Land des gewöhnlichen Aufenthalts/ }), "Iran");
    await expect.poll(() => calls.patches.at(-1)).toEqual({ habitual_residence_country: "IR" });
    await expect(proof).toHaveAttribute("data-required", "true");
    await expect(proof).toContainText("erforderlich");
    // "Required" only: why it is required this time is never said (no tipping-off).
    await expect(proof).not.toContainText("Geldwäschegesetz");

    await page.locator("#lead-request-payer-funds-proof-files").setInputFiles({
      name: "kontoauszug.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.from("%PDF-1.4 synthetic"),
    });
    await expect(proof.getByTestId("lead-request-payer-funds-proof-list")).toContainText("kontoauszug.pdf");
    expect(calls.uploads).toBe(1);
    await expect(section.getByTestId("lead-request-payer-missing-own")).toHaveCount(0);

    // Every body held only keys the parent may write.
    for (const patch of calls.patches) {
      for (const key of Object.keys(patch)) expect(WRITABLE).toContain(key);
    }
    expect(calls.other).toEqual([]);

    const submit = section.getByTestId("lead-request-payer-submit");
    await expect(needs).toHaveText(/Zum Senden fehlt noch:\s*Bestätigung, dass Ihre Angaben vollständig und richtig sind/);
    // A press without the confirmation sends nothing and says why.
    await submit.click();
    await expect(section.getByRole("alert")).toContainText("Bitte bestätigen Sie Ihre Angaben, bevor Sie sie senden.");
    expect(calls.submits).toEqual([]);
    await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
    await expect(needs).toHaveCount(0);
    await expect(submit).toBeEnabled();
    await page.screenshot({ path: testInfo.outputPath("lead-cabinet-payer-filled-de-desktop.png"), animations: "disabled", fullPage: true });
    await submit.click();
    await expect(section.getByTestId("lead-request-payer-sent")).toContainText(
      "Ihre Angaben als zahlende Person wurden am 06.10.2026 · 12:30 gesendet.",
    );
    expect(calls.submits).toEqual([{ declared_correct: true }]);
    await expect(fields.getByRole("textbox", { name: /Beruf \/ Tätigkeit/ })).toBeDisabled();
    await expect(section.getByTestId("lead-request-payer-submit")).toHaveCount(0);

    // The request itself does not wait for the payer's questions.
    await page.locator('[data-step="send"]').dispatchEvent("click");
    await expect(page.getByTestId("lead-request-missing")).toHaveCount(0);
  });

  test("what the representatives' block still lacks is named with that section, and the phone layout holds", async ({ page }, testInfo) => {
    const { calls } = await setup(page, { representativeMissing: ["birth_place", "id_document_upload"] });
    for (const width of [1440, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto("/");
      await step(page, "billing");
      const section = page.getByTestId("lead-request-payer-questionnaire");
      await section.getByTestId("lead-request-payer-notice").getByRole("checkbox", { name: "Ich habe die Datenschutzhinweise gelesen." }).check();
      await expect(section.getByTestId("lead-request-payer-fields")).toBeVisible();
      const elsewhere = section.getByTestId("lead-request-payer-missing-representatives");
      // Shown after a press on send; the press sends nothing while something is missing.
      await expect(elsewhere).toHaveCount(0);
      await section.getByTestId("lead-request-payer-declaration").getByRole("checkbox").check();
      await section.getByTestId("lead-request-payer-submit").click();
      await expect(elsewhere).toContainText("Bitte im Abschnitt „Gesetzliche Vertreter“ ergänzen:");
      await expect(elsewhere.getByRole("listitem")).toHaveText([
        "Geburtsort",
        // The paying parent's own copy (owner report 2026-10-21), not the child's.
        "Ihr Ausweisdokument (Elternteil / gesetzlicher Vertreter)",
      ]);
      expect(await overflow(page), `${width}px`).toBeLessThanOrEqual(1);
      await section.scrollIntoViewIfNeeded();
      await page.screenshot({ path: testInfo.outputPath(`lead-cabinet-payer-elsewhere-de-${width}.png`), animations: "disabled", fullPage: true });
      // The box carries the way to that section: the first step, where the parents are named.
      await elsewhere.getByRole("button", { name: "Zum Abschnitt „Gesetzliche Vertreter“" }).click();
      await expect(page.getByTestId("lead-request-step")).toHaveAttribute("data-current-step", "person");
    }
    // The answers here cannot send it while the person's data are missing.
    expect(calls.submits).toEqual([]);
  });

  test("after sending, the paying parent reads where the documents for signing stand", async ({ page }, testInfo) => {
    const { state } = await setup(page, {
      submitted: true,
      summarySignature: { status: "sent", sent_at: "2026-10-06T12:00:00Z", signed_at: null },
    });
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto("/");
    await step(page, "billing");
    const section = page.getByTestId("lead-request-payer-questionnaire");
    await expect(section.getByTestId("lead-request-payer-sent")).toContainText("Ihre Angaben als zahlende Person wurden am 06.10.2026 · 12:30 gesendet.");

    // From the request's short form: the questionnaire's answer does not name the package and keeps it.
    const status = section.getByTestId("lead-request-payer-signature");
    await expect(status).toHaveAttribute("data-status", "sent");
    await expect(status).toHaveText(
      "Unterlagen zur Unterschrift: Wir haben Ihnen am 06.10.2026 die Dokumente zur qualifizierten elektronischen Signatur gesendet. Die Einladung kommt per E-Mail von unserem Partner Skribble; dort bestätigen Sie auch Ihre Identität.",
    );
    // The parent pays: no consent to send oneself the cost estimate is asked in "who pays".
    await expect(page.getByTestId("lead-request-payer-cost-estimate-consent")).toHaveCount(0);

    // Signed and back at GMED: the questionnaire says so and wins over the short form.
    state.questionnaireSignature = { status: "signed", sent_at: "2026-10-06T12:00:00Z", signed_at: "2026-10-08T09:00:00Z" };
    await page.reload();
    await step(page, "billing");
    await expect(status).toHaveAttribute("data-status", "signed");
    await expect(status).toHaveText("Vielen Dank – die unterschriebenen Unterlagen sind am 08.10.2026 bei GMED eingegangen.");
    for (const width of [1440, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await status.scrollIntoViewIfNeeded();
      expect(await overflow(page), `${width}px`).toBeLessThanOrEqual(1);
      await page.screenshot({ path: testInfo.outputPath(`lead-cabinet-payer-signature-de-${width}.png`), animations: "disabled", fullPage: true });
    }

    // No package any more (withdrawn): nothing is said.
    state.questionnaireSignature = null;
    await page.reload();
    await step(page, "billing");
    await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
    await expect(status).toHaveCount(0);
  });

  test("an older server says nothing about signing: the section is as before", async ({ page }) => {
    await setup(page, { submitted: true });
    await page.goto("/");
    await step(page, "billing");
    const section = page.getByTestId("lead-request-payer-questionnaire");
    await expect(section.getByTestId("lead-request-payer-sent")).toBeVisible();
    await expect(section.getByTestId("lead-request-payer-signature")).toHaveCount(0);
  });

  test("the other parent, who does not pay, and an adult self-payer see no such section", async ({ page }) => {
    const other = await setup(page, { paying: false });
    await page.goto("/");
    await step(page, "billing");
    await expect(page.getByRole("heading", { name: TITLE })).toHaveCount(0);
    await expect(page.getByTestId("lead-request-payer-questionnaire")).toHaveCount(0);
    await step(page, "billing");
    await expect(page.getByTestId("lead-request-payment-route-by-payer")).toBeVisible();
    expect(other.calls.loads).toBe(0);

    await page.unrouteAll({ behavior: "ignoreErrors" });
    const adult = await setup(page, { adult: true });
    await page.goto("/");
    await step(page, "billing");
    await expect(page.getByTestId("lead-request-payer-questionnaire")).toHaveCount(0);
    await step(page, "billing");
    await expect(page.getByTestId("lead-request-billing")).toBeVisible();
    expect(adult.calls.loads).toBe(0);
  });
});
