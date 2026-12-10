import { expect, test, type Page, type Route } from "@playwright/test";
import { readFileSync, readdirSync } from "node:fs";

const previewPdf = readFileSync(new URL("./fixtures/signature-preview.pdf", import.meta.url));

test("document queue navigation and translation status filters stay usable on a phone", async ({ page }) => {
  await prepare(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/documents/intake");
  const nav = page.getByRole("navigation", { name: "Dokumente", exact: true });
  const current = nav.locator('a[aria-current="page"]');
  await expect(current).toHaveAccessibleName("Dokumenten-Inbox");
  await page.getByRole("button", { name: "Hochladen", exact: true }).click();
  const upload = page.getByRole("dialog", { name: "Eingehende Dokumente hochladen" });
  await expect(upload.getByRole("heading").locator('[data-slot="heading-marker"]')).toBeVisible();
  await expect(upload.getByRole("button", { name: "Scannen", exact: true })).toBeVisible();
  await upload.getByRole("button", { name: "Schließen", exact: true }).first().click();
  await expect(upload).toHaveCount(0);

  await nav.getByRole("link", { name: "Übersetzungsanfragen" }).click();
  await expect(current).toHaveAccessibleName("Übersetzungsanfragen");
  const filters = page.getByRole("group", { name: "Status", exact: true });
  await expect(filters.getByRole("button", { pressed: true })).toHaveAccessibleName("Offen");
  for (const [label, statuses] of [
    ["Abgeschlossen", "completed"],
    ["Abgebrochen", "cancelled"],
    ["Alle Status", "pending,in_progress,completed,cancelled"],
  ]) {
    const response = page.waitForResponse(result => {
      const request = new URL(result.url());
      return request.pathname.endsWith("/documents/translation-requests") && request.searchParams.get("status") === statuses;
    });
    await filters.getByRole("button", { name: label }).click();
    await response;
    await expect(filters.getByRole("button", { pressed: true })).toHaveAccessibleName(label);
    await expect(page.getByText("Keine Ergebnisse", { exact: true }).filter({ visible: true })).toBeVisible();
  }
});

test("document title moves between the staff top bar and the mobile document header", async ({ page }) => {
  await prepare(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/documents/${documentId}`);

  const title = { name: document.auto_name, level: 1, exact: true };
  const topbar = page.locator("#topbar-page-slot");
  const card = page.locator("header").filter({ has: page.getByText(document.original_filename, { exact: true }) });
  await expect(topbar.getByRole("heading", title)).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(card.getByRole("heading", title)).toBeVisible();
  await expect(page.getByRole("heading", title)).toHaveCount(1);
  await expect(card.getByRole("button", { name: /Elektronische Unterschrift/ })).toBeInViewport();
});

test("document upload offers searchable localized types and automatic classification", async ({ page }) => {
  await prepare(page);
  await page.addInitScript(() => localStorage.setItem("gmed_lang", "ru"));
  await page.route("**/api/v1/documents/meta/categories", route => route.fulfill({
    json: { categories: [], arts: ["passport", "lab_results"] },
  }));
  await page.goto("/documents");
  await page.getByRole("button", { name: "Загрузить", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Загрузить", exact: true });
  const type = dialog.getByRole("combobox", { name: "Тип документа", exact: true });
  await expect(type).toContainText("Автоматически");
  await type.click();
  await page.getByRole("option", { name: "Паспорт", exact: true }).click();
  await expect(type).toContainText("Паспорт");
  await type.click();
  await page.getByRole("option", { name: "Автоматически", exact: true }).click();
  await expect(type).toContainText("Автоматически");
  await expect(dialog.getByPlaceholder("Необязательно. Оставьте пустым для автоклассификации.")).toHaveCount(0);
});

for (const prefix of ["ADMIN-DSGVO-", "ADMIN-Schweigepflichtsentbindung"]) {
  test(`signature preview renders the stored ${prefix} document`, async ({page}) => {
    await prepare(page);
    const directory = new URL("../../../docs/print/", import.meta.url);
    const filename = readdirSync(directory).find(name => name.startsWith(prefix) && name.endsWith(".pdf"))!;
    const pdf = readFileSync(new URL(encodeURIComponent(filename), directory));
    const errors: string[] = [];
    page.on("console", message => { if (["warning", "error"].includes(message.type())) errors.push(message.text()); });
    await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({contentType:"application/pdf", body:pdf}));
    await page.goto(`/documents/${documentId}`);
    await page.getByRole("button", {name:"Elektronische Unterschrift: vertrag.pdf", exact:true}).click();
    const dialog = page.getByRole("dialog", {name:"Elektronische Unterschrift", exact:true});
    try { await expect(dialog.getByRole("img", {name:"PDF, Seite 1", exact:true})).toBeVisible(); }
    finally { await test.info().attach("preview-console", {body:JSON.stringify(errors), contentType:"application/json"}); }
    await expect(dialog.getByRole("button", {name:"Erneut laden", exact:true})).toHaveCount(0);
  });
}

test("signature preview reads valid PDF bytes with a generic download content type", async ({page}) => {
  await prepare(page);
  await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({contentType:"application/octet-stream", body:previewPdf}));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", {name:"Elektronische Unterschrift: vertrag.pdf", exact:true}).click();
  await expect(page.getByRole("dialog").getByRole("img", {name:"PDF, Seite 1", exact:true})).toBeVisible();
});

for (const [status, message] of [[403, /Kein Zugriff/], [404, /Datei dieses Dokuments fehlt/], [410, /Datei dieses Dokuments fehlt/]] as const) {
  test(`signature preview explains file response ${status}`, async ({page}) => {
    const fixture = await prepare(page);
    await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({status, json:{error:"private storage detail"}}));
    await page.goto(`/documents/${documentId}`);
    await page.getByRole("button", {name:"Elektronische Unterschrift: vertrag.pdf", exact:true}).click();
    const dialog = page.getByRole("dialog", {name:"Elektronische Unterschrift", exact:true});
    await expect(dialog.getByRole("alert")).toContainText(message);
    await expect(dialog.getByText("private storage detail", {exact:true})).toHaveCount(0);
    await expect(dialog.getByRole("button", {name:"Zur Unterschrift senden", exact:true})).toBeDisabled();
    expect(fixture.submissions).toHaveLength(0);
  });
}

const documentId = "ea3a0c15-792b-4a3a-9a7e-006300000001";

for (const lang of ["ru", "de"] as const) {
  for (const template of ["privacy_information", "cost_estimate"] as const) {
    test(`signing package previews a separate non-signing ${template} attachment in ${lang}`, async ({ page }) => {
      const fixture = await prepare(page);
      await page.addInitScript(value => localStorage.setItem("gmed_lang", value), lang);
      const attachment = "ea3a0c15-792b-4a3a-9a7e-006300000002";
      const signers = [{ first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" }];
      const sent = fixture.packageSubmissions;
      // The document requires its informational companion as a read-only attachment.
      await page.route("**/api/v1/signature-packages/candidates?*", route => route.fulfill({ json: {
        ...candidatesFor(documentId, { companion: template }),
        attachments: [{ id: attachment, title: "Information PDF", template, art: template, version: 2, order_id: null, size: 1000 }],
      } }));
      await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
        enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: false, ineligible_reason: null, suggested_signers: signers,
        requests: sent.length ? [{ id: "package-fixture", status: "submission_unknown", signers, test_mode: false, evidence: {}, created_at: document.created_at }] : [] } }));
      await page.goto(`/documents/${documentId}`);
      await page.getByRole("button", { name: lang === "ru" ? "Электронная подпись: vertrag.pdf" : "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
      const dialog = page.getByRole("dialog", { name: lang === "ru" ? "Электронная подпись" : "Elektronische Unterschrift", exact: true });
      // The whole package renders as one scroll (3501e757): the signing document, then the attachment.
      const pageLabel = lang === "ru" ? "PDF, страница" : "PDF, Seite";
      await expect(dialog.getByRole("img", { name: `vertrag.pdf. ${pageLabel} 1`, exact: true })).toBeVisible();
      const attachmentPage = dialog.getByRole("img", { name: `Information PDF. ${pageLabel} 2`, exact: true });
      await expect(attachmentPage).toBeAttached();
      // The row names the file and, in its own chip since 7b4c4136, what it is for.
      await expect(dialog.getByRole("navigation", { name: lang === "ru" ? "Документы пакета" : "Dokumente des Pakets", exact: true })
        .getByRole("button").filter({ hasText: "Information PDF" }))
        .toContainText(lang === "ru" ? "для ознакомления" : "zur Kenntnisnahme");
      const sendLabel = lang === "ru" ? "Отправить пакет на подпись" : "Paket zur Unterschrift senden";
      const send = dialog.getByRole("button", { name: sendLabel, exact: true });
      // Sending needs the explicit confirmation that every PDF of the package was checked.
      await expect(send).toBeDisabled();
      // Reviewing the attachment opens it on its own, with a way back to the whole package.
      await dialog.getByRole("region", { name: lang === "ru" ? "Приложения для ознакомления" : "Anlagen zur Kenntnisnahme", exact: true })
        .getByRole("button", { name: lang === "ru" ? "Проверить" : "Prüfen", exact: true }).click();
      await expect(dialog.getByRole("img", { name: `${pageLabel} 1`, exact: true })).toBeVisible();
      await expect(dialog.getByRole("button", { name: lang === "ru" ? "Ко всему пакету" : "Zum gesamten Paket", exact: true })).toBeVisible();
      await dialog.getByRole("checkbox").last().check();
      await expect(send).toBeEnabled();
      await send.click();
      await expect.poll(() => sent.length).toBe(1);
      expect(sent[0]).toEqual({ document_ids: [documentId], signers, attachment_ids: [attachment], level: "QES", language: "de" });
      await expect(dialog.getByRole("button", { name: sendLabel, exact: true })).toHaveCount(0);
    });
  }
}
test("package composer adds a document of the same patient, previews both and lists the package", async ({ page }) => {
  const fixture = await prepare(page);
  const secondId = "ea3a0c15-792b-4a3a-9a7e-006300000005";
  const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
  await page.route("**/api/v1/signature-packages/candidates?*", route => route.fulfill({ json: {
    ...candidatesFor(documentId),
    documents: [
      candidatesFor(documentId).documents[0],
      { ...candidatesFor(secondId).documents[0], title: "Einwilligung Datenschutz", template: "privacy_consents", signer_policy: "client_only", minimum_level: "AES", has_frames: false, frame_roles: [] },
    ],
  } }));
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: false, ineligible_reason: null, suggested_signers: [client, agency],
    requests: fixture.packageSubmissions.length ? [{ id: "signature-fixture", status: "pending", test_mode: false, signers: [client], evidence: {}, has_report: false,
      result_document_id: null, last_error: null, created_at: document.created_at, is_package: true, level: "QES",
      members: [
        { document_id: documentId, position: 0, page_start: 1, page_count: 1, result_document_id: null, accessible: true, title: "Rahmenvertrag – Testperson", template: null, version: 1 },
        { document_id: secondId, position: 1, page_start: 2, page_count: 1, result_document_id: null, accessible: true, title: "Einwilligung Datenschutz", template: "privacy_consents", version: 1 },
      ] }] : [] } }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await dialog.getByRole("combobox", { name: "Dokument dieser Person hinzufügen", exact: true }).click();
  await page.getByRole("option", { name: /Einwilligung Datenschutz/ }).click();
  // Both PDFs are previewed as one package before anything can be sent.
  await expect(dialog.getByRole("img", { name: /^Einwilligung Datenschutz\. PDF, Seite \d+$/ }).first()).toBeAttached();
  await expect(dialog.getByText("Kein Unterschriftsfeld – Skribble platziert die Signatur selbst.", { exact: true })).toBeVisible();
  // A consent makes it a patient-side package: the agency suggestion leaves.
  await expect(dialog.getByText("Max Muster", { exact: true })).toHaveCount(0);
  await dialog.getByRole("checkbox", { name: /Ich habe alle PDFs des Pakets/ }).check();
  const send = dialog.getByRole("button", { name: "Paket zur Unterschrift senden", exact: true });
  await expect(send).toBeEnabled();
  await send.click();
  await expect.poll(() => fixture.packageSubmissions.length).toBe(1);
  expect(fixture.packageSubmissions[0]).toEqual({ document_ids: [documentId, secondId], signers: [client], attachment_ids: [], level: "QES", language: "de" });
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("status").filter({ hasText: "Skribble hat die Signaturanfrage angenommen." })).toBeVisible();
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  await expect(dialog.getByText("Paket aus 2 Dokumenten – eine signierte PDF", { exact: true })).toBeVisible();
  // One row per document: number, title and version, then the chips.
  const firstMember = dialog.locator("[data-signature-member]").first();
  await expect(firstMember).toContainText("1. Rahmenvertrag – Testperson · v1");
  await expect(firstMember.getByText("dieses Dokument", { exact: true })).toBeVisible();
  await expect(firstMember.getByText("S. 1", { exact: true })).toBeVisible();
});

const document = { id: documentId, auto_name: "Rahmenvertrag – Testperson", original_filename: "vertrag.pdf", art: "framework_contract", category: "administrative", status: "active", visibility: "internal", is_medical: false, mime_type: "application/pdf", has_stored_file: true, file_size: 1000, version_root_document_id: documentId, version_number: 1, version_count: 1, is_latest_version: true, patient_id: null, order_id: null, appointment_id: null, klinik: null, ursprung: null, notes: null, generated_template_id: "framework_contract", data_sensitivity: "internal", created_at: "2026-09-05T10:00:00Z", updated_at: "2026-09-05T10:00:00Z" };

/** Candidate list of the package composer: the opened document alone. */
function candidatesFor(id: string, patch: Record<string, unknown> = {}) {
  return {
    scope: { patient_id: null, lead_id: null },
    documents: [{ id, title: document.auto_name, template: null, art: document.art, version: 1, order_id: null, size: 1000,
      signer_policy: "flexible", minimum_level: "QES", frame_roles: ["client", "agency"], has_frames: true, companion: null,
      is_medical: false, pending_elsewhere: false, electronic_form_excluded: null, ineligible_reason: null, ...patch }],
    attachments: [], preset_document_ids: [], suggested_signers: [], suggested_language: "de", languages: ["de", "en", "fr", "it"],
    limits: { max_documents: 10, max_bundle_bytes: 18 * 1024 * 1024, max_expiry_days: 180, max_message_chars: 500 },
  };
}

/** The earlier per-document request shape, so recipient assertions stay readable. */
function legacySubmission(body: { signers: unknown[]; attachment_ids?: string[] }) {
  return { signers: body.signers, ...(body.attachment_ids?.length ? { attachment_document_id: body.attachment_ids[0] } : {}) };
}

async function prepare(page: Page, enabled = true) {
  await page.routeWebSocket("**/api/**", socket => socket.close());
  const submissions: unknown[] = [];
  const packageSubmissions: Record<string, unknown>[] = [];
  const connections: unknown[] = [];
  let defaults: unknown[] = [];
  const defaultSaves: unknown[] = [];
  let configured = enabled;
  let connectionUsername: string | null = null;
  let connectionMode = "demo";
  let status = "";
  await page.addInitScript(() => {
    localStorage.setItem("gmed_access_token", "signature-fixture");
    localStorage.setItem("gmed_refresh_token", "signature-fixture-refresh");
    if (!localStorage.getItem("gmed_lang")) localStorage.setItem("gmed_lang", "de");
  });
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    let body: unknown = [];
    if (path === "/me") body = { id: documentId, email: "fixture@example.org", name: "Signaturtest", role: "ceo", created_at: document.created_at };
    // The fixture token has no expiry, so the session refreshes whenever the window regains focus.
    if (path === "/auth/refresh") body = { access_token: "signature-fixture", refresh_token: "signature-fixture-refresh" };
    if (path === "/documents") body = [document];
    if (path === `/documents/${documentId}`) body = document;
    if (path === `/documents/${documentId}/versions`) body = [document];
    if (path === "/documents/meta/categories") body = { categories: [], arts: [] };
    if (/^\/documents\/[^/]+\/download$/.test(path)) {
      await route.fulfill({ contentType: "application/pdf", body: previewPdf });
      return;
    }
    if (path === "/document-signatures/signer-defaults") {
      if (route.request().method() === "PUT") {
        defaults = route.request().postDataJSON().signers;
        defaultSaves.push(defaults);
      }
      body = { signers: defaults };
    }
    if (path === "/documents/templates") body = { templates: [], text_blocks: [] };
    if (path === `/documents/${documentId}/text-extraction`) body = null;
    if (path === "/document-signatures/connection") {
      if (route.request().method() === "POST") {
        const credentials = route.request().postDataJSON();
        connections.push(credentials); configured = true;
        connectionUsername = credentials.username; connectionMode = credentials.mode;
      }
      body = { configured, region: "DE", mode: connectionMode, username: connectionUsername, source: "database" };
    }
    if (path === "/signature-packages/candidates") {
      body = candidatesFor(new URL(route.request().url()).searchParams.get("document_id") ?? documentId);
    }
    if (path === "/signature-packages" && route.request().method() === "POST") {
      const sent = route.request().postDataJSON();
      packageSubmissions.push(sent); submissions.push(legacySubmission(sent)); status = "submission_unknown";
      await route.fulfill({ status: 202, json: { id: "signature-fixture" } });
      return;
    }
    if (path === `/documents/${documentId}/signature-requests`) {
      if (route.request().method() === "POST") {
        submissions.push(route.request().postDataJSON()); status = "submission_unknown"; body = { id: "signature-fixture" };
      } else body = { enabled: configured, region: "DE", test_mode: false, can_send: true, can_configure: true, ineligible_reason: status === "completed" ? "document_superseded" : null,
        requests: status ? [{ id: "signature-fixture", status, test_mode: false, signers: (submissions[0] as { signers: unknown[] }).signers, evidence: { signatures: ["erika@example.org", "max@example.org"].map(email => ({ email, status: status === "completed" ? "SIGNED" : "OPEN", signed_at: status === "completed" ? document.created_at : null })) }, has_report: status === "completed", result_document_id: status === "completed" ? documentId : null, last_error: null, created_at: document.created_at }] : [] };
    }
    await route.fulfill({ contentType: "application/json", body: JSON.stringify(body) });
  });
  return { submissions, packageSubmissions, connections, defaultSaves, setStatus: (next: string) => { status = next; }, complete: () => { status = "completed"; } };
}

for (const lang of ["ru", "de"] as const) {
  test(`paper scan is electronically re-signed only after explicit opt-in in ${lang}`, async ({ page }) => {
    const fixture = await prepare(page);
    await page.setViewportSize(lang === "ru" ? { width: 390, height: 844 } : { width: 1440, height: 1000 });
    await page.addInitScript(value => localStorage.setItem("gmed_lang", value), lang);
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const signers = [{ first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" },
      { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" }];
    await page.route("**/api/v1/signature-packages/candidates?*", route => route.fulfill({ json: {
      ...candidatesFor(documentId, { paper_signed: true, signer_policy: "both_parties" }), suggested_signers: signers,
    } }));
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => {
      if (fixture.packageSubmissions.length) return route.fallback();
      return route.fulfill({ json: { enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: true,
        signer_policy: "both_parties", ineligible_reason: "document_already_signed", paper_resign_available: true, suggested_signers: signers, requests: [] } });
    });
    await page.goto(`/documents/${documentId}`);
    await page.getByRole("button", { name: `${tx("Электронная подпись", "Elektronische Unterschrift")}: vertrag.pdf`, exact: true }).click();
    const dialog = page.getByRole("dialog", { name: tx("Электронная подпись", "Elektronische Unterschrift"), exact: true });
    expect(fixture.packageSubmissions).toHaveLength(0);
    await expect(dialog.getByRole("button", { name: tx("Отправить на подпись", "Zur Unterschrift senden"), exact: true })).toHaveCount(0);
    await dialog.getByRole("button", { name: tx("Электронно подписать бумажную копию", "Papierkopie zusätzlich elektronisch unterschreiben"), exact: true }).click();
    const paper = dialog.getByRole("checkbox", { name: /Повторно подписать эту бумажную копию|Diese Papierkopie zusätzlich/ });
    await expect(paper).toBeChecked();
    await page.screenshot({ path: `../.tmp/release-signature-progress-20261015/onboarding-paper-${lang}.png` });
    await expect(dialog.getByRole("img", { name: /PDF, (Seite|страница) 1/ })).toBeVisible();
    await dialog.getByRole("checkbox", { name: /Я проверил сохранённый PDF|Ich habe die gespeicherte PDF/ }).check();
    const send = dialog.getByRole("button", { name: tx("Отправить на подпись", "Zur Unterschrift senden"), exact: true });
    await expect(send).toBeEnabled();
    await send.click();
    await expect.poll(() => fixture.packageSubmissions.length).toBe(1);
    expect(fixture.packageSubmissions[0]).toMatchObject({ document_ids: [documentId], paper_signed_document_ids: [documentId] });
    await expect(send).toHaveCount(0);
  });
}

test("initial onboarding manifest keeps missing forms visible and blocks incomplete sending", async ({ page }) => {
  const fixture = await prepare(page);
  const paperId = "ea3a0c15-792b-4a3a-9a7e-006300000077";
  const manifest = { expected_count: 6, items: [
    { template: "single_order", document_id: documentId, title: "Order", version: 1, state: "ready", reason: null, paper_signed: false, pending_elsewhere: false },
    { template: "framework_contract", document_id: paperId, title: "Paper contract", version: 2, state: "signed", reason: null, paper_signed: true, pending_elsewhere: false },
    ...["order_cost_estimate", "lead_self_disclosure", "confidentiality_release", "privacy_consents"].map(template => ({
      template, document_id: null, title: null, version: null, state: "missing", reason: "document_missing", paper_signed: false, pending_elsewhere: false,
    })),
  ] };
  const signers = [{ first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" }];
  await page.route("**/api/v1/signature-packages/candidates?*", route => route.fulfill({ json: {
    ...candidatesFor(documentId), onboarding_manifest: manifest, suggested_signers: signers,
    documents: [...candidatesFor(documentId).documents, ...candidatesFor(paperId, { paper_signed: true, title: "Paper contract" }).documents],
  } }));
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: true, ineligible_reason: null,
    suggested_signers: signers, requests: [], onboarding_manifest: manifest,
  } }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(dialog.locator("[data-onboarding-manifest] li")).toHaveCount(6);
  await expect(dialog.locator("[data-onboarding-manifest]")).toContainText("Patientenformular");
  const paperChoice = dialog.getByRole("checkbox", { name: "In das elektronische Paket aufnehmen: Rahmenvertrag", exact: true });
  await expect(paperChoice).not.toBeChecked();
  await dialog.getByRole("button", { name: "Verfügbare auswählen, einschließlich Papierkopien", exact: true }).click();
  await expect(paperChoice).toBeChecked();
  await expect(dialog.locator(`[data-package-document="${paperId}"]`)).toBeVisible();
  await expect(dialog.getByRole("img", { name: "vertrag.pdf. PDF, Seite 1", exact: true })).toBeVisible();
  await page.screenshot({ path: "../.tmp/release-signature-progress-20261015/onboarding-manifest.png" });
  await dialog.getByRole("checkbox", { name: /Ich habe alle PDFs/ }).check();
  await expect(dialog.getByRole("button", { name: "Paket zur Unterschrift senden", exact: true })).toBeDisabled();
  expect(fixture.packageSubmissions).toHaveLength(0);
});

for (const lang of ["ru", "de"] as const) {
  test(`individual signer states distinguish readiness, sequence and errors in ${lang}`, async ({ page }, testInfo) => {
    const fixture = await prepare(page);
    await page.addInitScript(value => localStorage.setItem("gmed_lang", value), lang);
    await page.route(`**/api/v1/documents/${documentId}`, route => route.fulfill({ json: {
      ...document, original_filename: "Kostenvoranschlag_zum_Einzelauftrag_Erika_Mustermann_10.11.2026.pdf",
    } }));
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const signers = [
      { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" },
      { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" },
    ];
    let agencyStatus = "WAITING";
    let checks = 0;
    await page.route("**/api/v1/document-signature-requests/sequence-fixture/refresh", route => {
      checks++;
      return route.fulfill({ json: { ok: true } });
    });
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
      enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: true,
      ineligible_reason: null, requests: [{
        id: "sequence-fixture", source_document_id: documentId, status: "pending", test_mode: false, signers,
        evidence: { signatures: signers.map((signer, index) => ({ email: signer.email, status: index === 0 ? "OPEN" : agencyStatus, signed_at: null })) },
        has_report: false, result_document_id: null, last_error: null, created_at: document.created_at,
        updated_at: `2026-09-07T12:00:0${checks}Z`,
      }],
    } }));
    await page.goto(`/documents/${documentId}`);
    await page.locator(`[data-document-signature-id="${documentId}"]`).click();
    const dialog = page.getByRole("dialog", { name: tx("Электронная подпись", "Elektronische Unterschrift"), exact: true });
    await expect(dialog.locator('[data-signature-signer="ready"]')).toContainText("Erika Mustermann");
    await expect(dialog.locator('[data-signature-signer="waiting"]')).toContainText("Max Muster");
    await expect(dialog.locator('[data-signature-signer="waiting"]')).toContainText(tx("Сначала ожидаются подписи: Erika Mustermann.", "Zuerst ausstehende Unterschriften: Erika Mustermann."));
    await expect(dialog.locator('[data-signature-provider-receipt]')).toContainText(tx("Доставка E-Mail не подтверждена.", "Die E-Mail-Zustellung ist nicht bestätigt."));
    await expect(dialog.getByText(tx("Приглашение отправлено на E-Mail.", "Die Einladung wurde per E-Mail versendet."), { exact: false })).toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
    const requestCard = dialog.locator('[data-signature-request="sequence-fixture"]');
    await expect.poll(() => requestCard.evaluate(card => {
      const modal = card.closest('[role="dialog"]')!;
      const bounds = modal.getBoundingClientRect();
      const request = card.getBoundingClientRect();
      return bounds.width <= window.innerWidth && modal.scrollWidth <= modal.clientWidth + 1
        && request.left >= bounds.left - 1 && request.right <= bounds.right + 1;
    })).toBe(true);
    await dialog.screenshot({ path: testInfo.outputPath(`signer-sequence-${lang}-mobile.png`) });
    const refresh = dialog.getByRole("button", { name: tx("Проверить статус", "Status prüfen"), exact: true });
    for (const [providerStatus, uiStatus, label] of [
      ["ERROR", "error", tx("Ошибка подписания", "Signatur fehlgeschlagen")],
      ["DECLINED", "declined", tx("Подпись отклонена", "Unterschrift abgelehnt")],
      ["UNKNOWN_NEW_STATE", "unconfirmed", tx("Статус требует проверки", "Status muss geprüft werden")],
      ["SIGNED", "signed", tx("Подписано", "Unterzeichnet")],
    ]) {
      agencyStatus = providerStatus;
      await refresh.click();
      await expect(dialog.locator(`[data-signature-signer="${uiStatus}"]`)).toContainText(label);
      await expect(dialog.locator('[data-signature-signer="waiting"]')).toHaveCount(0);
    }
    expect(fixture.submissions).toEqual([]);
    expect(fixture.packageSubmissions).toEqual([]);
    await expect(dialog.getByRole("button", { name: tx("Отправить на подпись", "Zur Unterschrift senden"), exact: true })).toHaveCount(0);
  });

  test(`manual status check reports the pending result and sync errors in ${lang}`, async ({ page }) => {
    await prepare(page);
    await page.addInitScript(value => localStorage.setItem("gmed_lang", value), lang);
    const signers = [
      { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" },
      { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" },
    ];
    let checks = 0;
    let staleReads = 0;
    await page.route("**/api/v1/document-signature-requests/pending-fixture/refresh", route => {
      checks++;
      staleReads = 1;
      return route.fulfill({ json: { ok: true } });
    });
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => {
      const revision = staleReads-- > 0 ? checks - 1 : checks;
      return route.fulfill({ json: {
        enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true,
        ineligible_reason: null, requests: [{
          id: "pending-fixture", source_document_id: documentId, status: "pending", test_mode: true, signers,
          evidence: { signatures: signers.map((signer, index) => ({ email: signer.email, status: revision >= 3 && index === 0 ? "SIGNED" : "OPEN", signed_at: null })) },
          has_report: false, result_document_id: null, last_error: revision === 2 ? "provider_http_error" : null,
          created_at: document.created_at, updated_at: `2026-09-07T12:00:0${revision}Z`,
        }],
      } });
    });
    await page.goto(`/documents/${documentId}`);
    await page.locator(`[data-document-signature-id="${documentId}"]`).click();
    const dialog = page.getByRole("dialog", { name: lang === "ru" ? "Электронная подпись" : "Elektronische Unterschrift", exact: true });
    await expect(dialog.getByText("DEMO · Skribble", { exact: true })).toBeVisible();
    await expect(dialog.getByText(lang === "ru" ? "Сервис подписи" : "Signaturdienst", { exact: true })).toHaveCount(0);
    const check = dialog.getByRole("button", { name: lang === "ru" ? "Проверить статус" : "Status prüfen", exact: true });
    await check.click();
    await expect(dialog.getByText(lang === "ru" ? /Проверка запрошена/ : /Prüfung angefordert/)).toBeVisible();
    await expect(dialog.locator('[data-signature-progress]')).toContainText(lang === "ru" ? "Подписи: 0/2" : "Unterschriften: 0/2", { timeout: 12000 });
    await check.click();
    await expect(dialog.getByText(lang === "ru" ? /Проверка не завершена/ : /Prüfung nicht abgeschlossen/)).toBeVisible({ timeout: 12000 });
    await check.click();
    await expect(dialog.locator('[data-signature-progress]')).toContainText(lang === "ru" ? "Подписи: 1/2" : "Unterschriften: 1/2", { timeout: 12000 });
    expect(checks).toBe(3);
    await dialog.screenshot({ path: `test-results/design-qa/signature-status-check-${lang}.png` });
  });
}

test("German workflow requires checked recipients and reconciles uncertain sending without duplication", async ({ page }) => {
  const fixture = await prepare(page);
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  await expect(page.getByText("QES / eIDAS · Skribble", { exact: true })).toBeVisible();
  await expect(page.getByText("Signaturdienst", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Skribble anmelden / verbinden", exact: true })).toHaveCount(0);
  const send = page.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await expect(send).toBeDisabled();
  for (const [index, name, surname, email] of [[0, "Erika", "Mustermann", "erika@example.org"], [1, "Max", "Muster", "max@example.org"]] as const) {
    await page.getByLabel("Vorname", { exact: true }).nth(index).fill(name);
    await page.getByLabel("Nachname", { exact: true }).nth(index).fill(surname);
    await page.getByLabel("E-Mail", { exact: true }).nth(index).fill(email);
  }
  await expect(send).toBeDisabled();
  await page.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ }).check();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true }).scrollIntoViewIfNeeded();
  await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
  await page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true }).screenshot({ path: "test-results/design-qa/signature-germany-mobile.png" });
  await send.click();
  await expect(page.getByText("Versand wird geprüft – bitte nicht erneut senden", { exact: true })).toBeVisible();
  await expect(send).toHaveCount(0);
  expect(fixture.submissions).toHaveLength(1);
  fixture.complete();
  await expect(page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true })).toHaveCount(0, { timeout: 12_000 });
  await expect(page.getByRole("status").filter({ hasText: "Skribble hat die Signaturanfrage angenommen." })).toBeVisible();
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  await expect(page.getByText("PDF und Protokoll gespeichert", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Signiertes PDF", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Signaturprotokoll", exact: true })).toBeVisible();
  for (const [label, path, filename] of [
    ["PDF herunterladen", `/documents/${documentId}/download`, "signed.pdf"],
    ["Signaturprotokoll", "/document-signature-requests/signature-fixture/report", "signature-report.pdf"],
  ]) {
    await page.route(`**/api/v1${path}`, route => route.fulfill({ contentType: "application/pdf", body: "%PDF-1.7\nfixture result\n%%EOF" }));
    const download = page.waitForEvent("download");
    await page.getByRole("button", { name: label, exact: true }).click();
    expect((await download).suggestedFilename()).toBe(filename);
  }
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true }).screenshot({ path: "test-results/design-qa/signature-germany-completed.png" });
});

test("unconfigured integration does not offer sending", async ({ page }) => {
  const fixture = await prepare(page, false);
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  // The unconfigured service is named without a how-to text (24b9f93b6, owner rule 2026-11-15).
  await expect(page.getByText("Skribble · Deutschland", { exact: true })).toBeVisible();
  await expect(page.getByText(/muss das deutsche Skribble-Konto eingerichtet/)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Zur Unterschrift senden", exact: true })).toHaveCount(0);
  expect(fixture.submissions).toHaveLength(0);
});

test("registry action opens the selected PDF without navigating the row and also works inside its preview", async ({ page }) => {
  const fixture = await prepare(page);
  const stateReads: string[] = [];
  page.on("request", request => { if (request.url().endsWith("/signature-requests")) stateReads.push(request.url()); });
  await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({ contentType: "application/pdf", body: previewPdf }));
  await page.goto("/documents");
  const action = page.locator(`[data-document-signature-id="${documentId}"]:visible`);
  await expect(action).toBeVisible();
  expect(stateReads).toHaveLength(0);
  await action.focus();
  await action.press("Enter");
  const signing = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(signing.locator('[data-slot="dialog-description"]')).toHaveText("vertrag.pdf");
  await expect(signing.getByLabel("Vorname", { exact: true }).first()).toBeVisible();
  await signing.getByLabel("Vorname", { exact: true }).first().press("ArrowDown");
  await expect(page).toHaveURL(/\/documents$/);
  expect(stateReads.length).toBeGreaterThan(0);
  expect(new Set(stateReads).size).toBe(1);
  await page.keyboard.press("Escape");
  await expect(signing).toHaveCount(0);
  await page.locator(`[data-document-preview-id="${documentId}"]:visible`).click();
  // PDFs are drawn by pdf.js (504b8ea2), not in an <iframe>.
  const preview = page.getByRole("dialog", { name: "vertrag.pdf", exact: true });
  await expect(preview).toBeVisible();
  await expect(preview.getByTestId("pdf-pages-preview")).toHaveAttribute("data-state", "ready");
  await preview.locator(`[data-document-signature-id="${documentId}"]`).click();
  await expect(signing.getByLabel("Vorname", { exact: true }).first()).toHaveValue("");
  await page.setViewportSize({ width: 390, height: 844 });
  await signing.screenshot({ path: "test-results/design-qa/signature-nested-mobile.png" });
  // Press Escape from inside the signing dialog, as a user working in it would.
  await signing.getByLabel("Vorname", { exact: true }).first().press("Escape");
  await expect(signing).toHaveCount(0);
  await expect(preview).toBeVisible();
  expect(fixture.submissions).toHaveLength(0);
});

test("contract picker uses its patient context and resets recipients when the PDF changes", async ({ page }) => {
  const fixture = await prepare(page);
  const patientId = "ea3a0c15-792b-4a3a-9a7e-006300000010";
  const contractId = "ea3a0c15-792b-4a3a-9a7e-006300000011";
  const secondId = "ea3a0c15-792b-4a3a-9a7e-006300000002";
  const contract = { id: contractId, patient_id: patientId, patient_name: "Testperson", patient_pid: "P-TEST", contract_number: "RV-TEST", status: "draft", signed_at: null, valid_from: null, valid_to: null, conditions: {}, created_at: document.created_at, updated_at: document.updated_at };
  const reads: string[] = [];
  const submissions: { path: string; body: unknown }[] = [];
  let releaseSecondPdf!: () => void;
  const secondPdfReady = new Promise<void>(resolve => { releaseSecondPdf = resolve; });
  await page.route("**/api/v1/framework-contracts**", route => route.fulfill({ json: new URL(route.request().url()).pathname.endsWith(contractId) ? contract : [contract] }));
  await page.route("**/api/v1/documents**", async route => {
    const url = new URL(route.request().url());
    if (url.pathname === "/api/v1/documents") {
      expect(url.searchParams.get("patient_id")).toBe(patientId);
      await route.fulfill({ json: [document, { ...document, id: secondId, auto_name: "Zweites PDF" }, { ...document, id: "image-only", mime_type: "image/png", auto_name: "Bild" }] });
    } else if (url.pathname.endsWith("/signature-requests")) {
      if (route.request().method() === "POST") {
        submissions.push({ path: url.pathname, body: route.request().postDataJSON() });
        return route.fulfill({ status: 202, json: { id: "selected-document-request" } });
      }
      reads.push(url.pathname);
      await route.fulfill({ json: { enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: true, ineligible_reason: null, requests: [] } });
    } else if (url.pathname === `/api/v1/documents/${secondId}/download`) {
      await secondPdfReady;
      await route.fulfill({ contentType: "application/pdf", body: readFileSync(new URL("./fixtures/signature-preview-multipage.pdf", import.meta.url)) });
    } else await route.fallback();
  });
  await page.goto(`/contracts?contract=${contractId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: RV-TEST", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const picker = dialog.getByRole("combobox", { name: "PDF auswählen", exact: true });
  await expect(picker).toBeVisible();
  expect(reads).toHaveLength(0);
  await picker.click();
  await expect(page.getByRole("option", { name: /Bild/ })).toHaveCount(0);
  await page.getByRole("option", { name: /Rahmenvertrag – Testperson/ }).click();
  const pdf = dialog.getByRole("img", { name: "PDF, Seite 1", exact: true });
  await expect(pdf).toHaveAttribute("data-document-id", documentId);
  await dialog.getByLabel("Vorname", { exact: true }).first().fill("Erika");
  await dialog.getByRole("checkbox", { name: /^Person auswählen 2:/ }).uncheck();
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
  await picker.click();
  await page.getByRole("option", { name: /Zweites PDF/ }).click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog.getByLabel("Vorname", { exact: true }).first()).toHaveValue("Erika");
  await expect(dialog.getByRole("checkbox", { name: /^Person auswählen 2:/ })).not.toBeChecked();
  await picker.click();
  await page.getByRole("option", { name: /Zweites PDF/ }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Ohne Speichern schließen", exact: true }).click();
  await expect(dialog.getByLabel("Vorname", { exact: true }).first()).toHaveValue("");
  await expect(dialog.getByRole("checkbox", { name: /^Person auswählen 2:/ })).toBeChecked();
  await expect(dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ })).not.toBeChecked();
  await expect(dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true })).toBeDisabled();
  expect([...new Set(reads)]).toEqual([`/api/v1/documents/${documentId}/signature-requests`, `/api/v1/documents/${secondId}/signature-requests`]);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await dialog.screenshot({ path: "test-results/design-qa/signature-contract-picker.png" });
  const signers = [
    { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" },
    { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" },
  ];
  for (const [index, signer] of signers.entries()) {
    await dialog.getByLabel("Vorname", { exact: true }).nth(index).fill(signer.first_name);
    await dialog.getByLabel("Nachname", { exact: true }).nth(index).fill(signer.last_name);
    await dialog.getByLabel("E-Mail", { exact: true }).nth(index).fill(signer.email);
  }
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ }).check();
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await expect(send).toBeDisabled();
  expect(submissions).toEqual([]);
  releaseSecondPdf();
  await expect(pdf).toHaveAttribute("data-document-id", secondId);
  await expect(dialog.getByLabel("PDF zur Unterschrift", { exact: true }).getByText("1 / 2", { exact: true })).toBeVisible();
  await send.click();
  await expect.poll(() => fixture.packageSubmissions.length).toBe(1);
  expect(fixture.packageSubmissions).toEqual([{ document_ids: [secondId], signers, attachment_ids: [], level: "QES", language: "de" }]);
  expect(submissions).toEqual([]);
});

test("connection protects edits, allows undo and closes cleanly after saving", async ({ page }) => {
  await prepare(page, false);
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const open = page.getByRole("button", { name: "Skribble anmelden / verbinden", exact: true });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Skribble verbinden", exact: true });
  const username = dialog.getByLabel("API-Benutzername", { exact: true });
  const key = dialog.getByLabel("API-Schlüssel", { exact: true });
  await username.fill("api_demo_fixture");
  await key.fill("fixture-secret-only");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(key).toHaveValue("fixture-secret-only");
  await username.fill("");
  await key.fill("");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  await open.click();
  await username.fill("api_demo_fixture");
  await key.fill("fixture-secret-only");
  await dialog.getByRole("button", { name: "Prüfen und verbinden", exact: true }).click();
  await expect(key).toHaveCount(0);
  await dialog.getByRole("button", { name: "Verbindung ändern", exact: true }).click();
  await expect(key).toHaveValue("");
  await key.fill("replacement-secret");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await dialog.getByRole("button", { name: "Änderungen verwerfen", exact: true }).click();
  await expect(key).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
});

test("configured connection checks explicitly and retains setup when active signatures block disconnect", async ({ page }) => {
  await prepare(page);
  const actions: string[] = [];
  let blockDisconnect = true;
  let checkFails = true;
  await page.route("**/api/v1/document-signatures/connection/*", async route => {
    const action = new URL(route.request().url()).pathname.split("/").pop()!;
    actions.push(action);
    if (action === "disconnect" && blockDisconnect) await route.fulfill({ status: 409, json: { error: "signature_account_has_pending_requests" } });
    else if (action === "check" && checkFails) await route.fulfill({ status: 503, json: { error: "provider_login_failed" } });
    else await route.fulfill({ json: {} });
  });
  await page.goto("/admin/api-connections");
  const disconnect = page.getByRole("button", { name: "Verbindung trennen", exact: true });
  const check = page.getByRole("button", { name: "Verbindung prüfen", exact: true });
  await expect(check).toBeEnabled();
  await expect(page.getByLabel("API-Schlüssel", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Verbindung ändern", exact: true }).click();
  await expect(disconnect).toBeEnabled();
  expect(actions).toEqual([]);
  await disconnect.click();
  await expect(page.getByRole("alert")).toHaveText("Bitte zuerst offene Signaturanfragen abschließen oder zurückziehen.");
  await expect(disconnect).toBeEnabled();
  await page.getByRole("button", { name: "Änderungen verwerfen", exact: true }).click();
  await check.click();
  await expect(page.getByRole("alert")).toHaveText("Verbindung nicht bestätigt. Bitte deutsches Konto und API-Zugang prüfen.");
  checkFails = false;
  await check.click();
  await expect(page.getByText("Verbindung erfolgreich geprüft.", { exact: true })).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
  blockDisconnect = false;
  await page.getByRole("button", { name: "Verbindung ändern", exact: true }).click();
  await disconnect.click();
  await expect(page.getByText("Verbindung getrennt.", { exact: true })).toBeVisible();
  await expect(disconnect).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Prüfen und verbinden", exact: true })).toBeDisabled();
  expect(actions).toEqual(["disconnect", "check", "check", "disconnect"]);
});

for (const [lang, mode] of [["ru", "demo"], ["de", "live"]] as const) {
  test(`connected ${mode} summary in ${lang} edits only on request and cancels without replacing credentials`, async ({ page }) => {
    const fixture = await prepare(page);
    await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
    const savedUsername = "api_demo_gmedagenturfrpatientenbetreuung_37a9_fixture";
    let releaseDiscovery!: () => void;
    const discovery = new Promise<void>(resolve => { releaseDiscovery = resolve; });
    await page.route("**/api/v1/document-signatures/connection", async route => {
      if (route.request().method() !== "GET") return route.fallback();
      await discovery;
      await route.fulfill({ json: { configured: true, region: "DE", mode, username: savedUsername, source: "database" } });
    });
    await page.goto("/admin/api-connections");
    const key = page.getByLabel(lang === "ru" ? "API-ключ" : "API-Schlüssel", { exact: true });
    const username = page.getByLabel(lang === "ru" ? "Имя API-пользователя" : "API-Benutzername", { exact: true });
    const change = page.getByRole("button", { name: lang === "ru" ? "Изменить подключение" : "Verbindung ändern", exact: true });
    await expect(page.getByText(lang === "ru" ? "Загрузка подключения…" : "Verbindung wird geladen…", { exact: true })).toBeVisible();
    await expect(key).toHaveCount(0);
    releaseDiscovery();
    await expect(change).toBeEnabled();
    await expect(page.getByText(savedUsername, { exact: true })).toBeVisible();
    await expect(page.getByText(lang === "ru" ? "Тестовый · DEMO" : "Echtbetrieb · QES / eIDAS", { exact: true })).toBeVisible();
    await expect(key).toHaveCount(0);
    await expect(username).toHaveCount(0);
    await expect(page.getByRole("button", { name: lang === "ru" ? "Проверить и подключить" : "Prüfen und verbinden", exact: true })).toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
    await page.screenshot({ path: `test-results/design-qa/signature-connected-${lang}-mobile.png` });
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.screenshot({ path: `test-results/design-qa/signature-connected-${lang}-desktop.png` });
    await change.click();
    await expect(username).toHaveValue(savedUsername);
    await expect(key).toHaveValue("");
    const save = page.getByRole("button", { name: lang === "ru" ? "Проверить и сохранить" : "Prüfen und speichern", exact: true });
    await expect(save).toBeDisabled();
    await username.fill("api_demo_replacement");
    await key.fill("replacement-secret");
    await expect(save).toBeEnabled();
    await page.getByRole("button", { name: lang === "ru" ? "Отменить изменения" : "Änderungen verwerfen", exact: true }).click();
    await expect(page.getByText(savedUsername, { exact: true })).toBeVisible();
    await expect(key).toHaveCount(0);
    expect(fixture.connections).toHaveLength(0);
    await change.click();
    await expect(username).toHaveValue(savedUsername);
    await expect(key).toHaveValue("");
    await key.fill("replacement-secret");
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
    await page.screenshot({ path: `test-results/design-qa/signature-edit-${lang}-mobile.png` });
    await save.click();
    await expect(key).toHaveCount(0);
    await expect(change).toBeEnabled();
    expect(fixture.connections).toEqual([{ username: savedUsername, api_key: "replacement-secret", mode }]);
    await change.click();
    await expect(key).toHaveValue("");
  });
}

test("uncertain creation stays disabled through failed reconciliation, then allows refresh and withdrawal", async ({ page }) => {
  const fixture = await prepare(page);
  let failReads = false;
  let postAttempts = 0;
  const requestPath = `**/api/v1/documents/${documentId}/signature-requests`;
  await page.route("**/api/v1/signature-packages", async route => {
    postAttempts++;
    // The server may have accepted a request before its response was lost.
    fixture.submissions.push(legacySubmission(route.request().postDataJSON()));
    fixture.setStatus("pending");
    failReads = true;
    await route.fulfill({ status: 504, json: { error: "gateway_timeout" } });
  });
  await page.route(requestPath, async route => {
    if (failReads) await route.fulfill({ status: 503, json: { error: "temporarily_unavailable" } });
    else await route.fallback();
  });
  const actions: string[] = [];
  await page.route("**/api/v1/document-signature-requests/signature-fixture/*", async route => {
    const action = new URL(route.request().url()).pathname.split("/").pop()!;
    actions.push(action);
    if (action === "withdraw") fixture.setStatus("withdrawn");
    await route.fulfill({ json: {} });
  });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  for (const [index, name, surname, email] of [[0, "Erika", "Mustermann", "erika@example.org"], [1, "Max", "Muster", "max@example.org"]] as const) {
    await page.getByLabel("Vorname", { exact: true }).nth(index).fill(name);
    await page.getByLabel("Nachname", { exact: true }).nth(index).fill(surname);
    await page.getByLabel("E-Mail", { exact: true }).nth(index).fill(email);
  }
  await page.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
  const send = page.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await send.click();
  await expect(page.getByRole("alert").first()).toBeVisible();
  await expect(send).toBeDisabled();
  await page.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).uncheck();
  await page.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
  await expect(send).toBeDisabled();
  expect(postAttempts).toBe(1);
  failReads = false;
  await expect(page.getByText("Unterschriften ausstehend", { exact: true })).toBeVisible({ timeout: 20_000 });
  await page.getByRole("button", { name: "Status prüfen", exact: true }).click();
  await page.getByRole("button", { name: "Anfrage zurückziehen", exact: true }).click();
  // The request's own badge: each signer row repeats the withdrawn state (2026-10-15).
  await expect(page.locator('[data-slot="badge"]', { hasText: "Anfrage zurückgezogen" })).toBeVisible();
  await expect(send).toBeDisabled();
  expect(actions).toEqual(["refresh", "withdraw"]);
  expect(postAttempts).toBe(1);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
});

test("view-only permissions show history without mutation controls", async ({ page }) => {
  const fixture = await prepare(page);
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: false, can_send: false, can_configure: false, ineligible_reason: null,
    requests: [{ id: "read-only", status: "pending", test_mode: false, signers: [], evidence: {}, has_report: false, result_document_id: null, last_error: null, created_at: document.created_at }],
  } }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  await expect(page.getByText("Unterschriften ausstehend", { exact: true })).toBeVisible();
  for (const name of ["Zur Unterschrift senden", "Status prüfen", "Anfrage zurückziehen"]) await expect(page.getByRole("button", { name, exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Skribble anmelden / verbinden", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Prüfen und verbinden", exact: true })).toHaveCount(0);
  expect(fixture.submissions).toHaveLength(0);
});

test("unavailable PDFs and denied document access cannot send invitations", async ({ page }) => {
  const fixture = await prepare(page);
  let forbidden = false;
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill(forbidden
      ? { status: 403, json: { error: "Insufficient permissions" } }
      : { json: { enabled: true, region: "DE", test_mode: false, can_send: true, can_configure: true, ineligible_reason: "pdf_required", requests: [] } });
  });
  await page.goto(`/documents/${documentId}`);
  const action = page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true });
  await action.click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(dialog.getByText(/Laden Sie zuerst die PDF-Version hoch/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");
  forbidden = true;
  await action.click();
  await expect(dialog.getByRole("alert")).toHaveText("Keine Berechtigung für die elektronische Signatur dieses Dokuments.");
  await expect(dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true })).toHaveCount(0);
  await page.route("**/api/v1/me", route => route.fulfill({ json: { id: documentId, email: "fixture@example.org", name: "Read only", role: "concierge", created_at: document.created_at } }));
  await page.reload();
  await expect(page.getByRole("heading", { name: document.auto_name, exact: true })).toBeVisible();
  await expect(action).toHaveCount(0);
  expect(fixture.submissions).toHaveLength(0);
});

for (const [lang, initialStatus] of [["ru", 503], ["de", 404]] as const) {
  test(`connection opens quietly after a ${initialStatus} discovery response in ${lang}`, async ({ page }) => {
    const fixture = await prepare(page, false);
    await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
    let rejectCredentials = true;
    let attemptedSaves = 0;
    await page.route("**/api/v1/document-signatures/connection", async route => {
      if (route.request().method() === "GET") {
        await route.fulfill({ status: initialStatus, json: { error: "connection_unavailable" } });
      } else if (rejectCredentials) {
        attemptedSaves++;
        await route.fulfill({ status: 422, json: { error: "signature_credentials_invalid" } });
      } else {
        await route.fallback();
      }
    });
    await page.goto("/admin/api-connections");
    const username = page.getByLabel(lang === "ru" ? "Имя API-пользователя" : "API-Benutzername", { exact: true });
    const key = page.getByLabel(lang === "ru" ? "API-ключ" : "API-Schlüssel", { exact: true });
    const save = page.getByRole("button", { name: lang === "ru" ? "Проверить и подключить" : "Prüfen und verbinden", exact: true });
    await expect(username).toBeEnabled();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(save).toBeDisabled();
    expect(attemptedSaves).toBe(0);
    await username.fill("api_demo_fixture");
    await key.fill("fixture-secret-only");
    await expect(page.getByRole("alert")).toHaveCount(0);
    await save.click();
    await expect(page.getByRole("alert")).toHaveText(lang === "ru"
      ? "Проверьте API-имя, ключ и выбранный режим."
      : "Bitte API-Benutzer, Schlüssel und Betriebsart prüfen.");
    expect(attemptedSaves).toBe(1);
    await expect(key).toHaveValue("fixture-secret-only");
    rejectCredentials = false;
    await save.click();
    await expect(key).toHaveCount(0);
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(fixture.connections).toHaveLength(1);
  });
}

test("separate German connection dialog validates setup and clears the secret", async ({ page }) => {
  const fixture = await prepare(page, false);
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const open = page.getByRole("button", { name: "Skribble anmelden / verbinden", exact: true });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Skribble verbinden", exact: true });
  await expect(dialog.getByRole("link", { name: "Skribble-Konto öffnen" })).toHaveAttribute("href", "https://my.skribble.de/");
  await expect(dialog.getByRole("link", { name: "Skribble-Konto öffnen" })).toHaveAttribute("target", "_blank");
  await dialog.getByLabel("API-Benutzername", { exact: true }).fill("api_demo_fixture");
  const key = dialog.getByLabel("API-Schlüssel", { exact: true });
  await expect(key).toHaveAttribute("type", "password");
  await key.fill("fixture-secret-only");
  await dialog.getByRole("button", { name: "Prüfen und verbinden", exact: true }).click();
  await expect(dialog.getByText("Verbindung geprüft und gespeichert.", { exact: true })).toBeVisible();
  await expect(key).toHaveCount(0);
  expect(fixture.connections).toEqual([{ username: "api_demo_fixture", api_key: "fixture-secret-only", mode: "demo" }]);
  expect(await page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain("fixture-secret-only");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(dialog).toBeVisible();
  await dialog.screenshot({ path: "test-results/design-qa/signature-login-mobile.png" });
  await expect(dialog.getByText("api_demo_fixture", { exact: true })).toBeVisible();
  await expect(dialog.getByLabel("API-Schlüssel", { exact: true })).toHaveCount(0);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await dialog.screenshot({ path: "test-results/design-qa/signature-login-desktop.png" });
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(open).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true })).toHaveCount(0);
  // One menu item for the external services: a tab for the signature (access
  // and representatives) and a tab for the e-mail.
  await expect(page.locator('nav a[href="/admin/signatures"]')).toHaveCount(0);
  await page.locator('nav a[href="/admin/api-connections"]').click();
  await expect(page).toHaveURL(/\/admin\/api-connections$/);
  await expect(page.getByRole("heading", { name: "API-Verbindungen", exact: true })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Elektronische Signatur · Skribble", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("api_demo_fixture", { exact: true })).toBeVisible();
  await expect(page.getByLabel("API-Schlüssel", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Vertretungen einrichten", exact: true })).toBeVisible();
  await page.getByRole("tab", { name: "E-Mail · eusend", exact: true }).click();
  await expect(page).toHaveURL(/\/admin\/api-connections\?tab=email$/);
  await expect(page.getByTestId("mail-connection")).toContainText("eusend");
  await expect(page.getByText("api_demo_fixture", { exact: true })).toHaveCount(0);
  // The former address of the signature page forwards here.
  await page.goto("/admin/signatures");
  await expect(page).toHaveURL(/\/admin\/api-connections$/);
  await expect(page.getByText("api_demo_fixture", { exact: true })).toBeVisible();
  await page.evaluate(() => localStorage.setItem("gmed_lang", "ru"));
  await page.reload();
  await expect(page.getByRole("heading", { name: "API-подключения", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Кабинет Skribble", exact: true })).toHaveAttribute("href", "https://my.skribble.de/");
  await page.locator('nav a[href="/admin/api-connections"]').scrollIntoViewIfNeeded();
  await page.screenshot({ path: "test-results/design-qa/signature-admin-desktop.png" });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
  await page.screenshot({ path: "test-results/design-qa/signature-admin-mobile.png" });
  expect(fixture.submissions).toHaveLength(0);
});

test("the eusend tab saves the key without showing it again and sends a test letter", async ({ page }) => {
  await prepare(page);
  let connection: Record<string, unknown> = {
    provider: "eusend",
    configured: false,
    reason_code: "mail_api_key_missing",
    source: "none",
    sender: null,
    reply_to: null,
    key_hint: null,
    console_url: "https://console.gmed-health.test",
  };
  const saves: unknown[] = [];
  const testLetters: unknown[] = [];
  await page.route("**/api/v1/mail/connection", async route => {
    if (route.request().method() === "GET") return route.fulfill({ json: connection });
    const body = route.request().postDataJSON() as { sender: string; reply_to: string | null };
    saves.push(body);
    connection = { ...connection, configured: true, reason_code: "ready", source: "database", sender: body.sender, reply_to: body.reply_to, key_hint: "…AB12" };
    return route.fulfill({ json: connection });
  });
  await page.route("**/api/v1/mail/connection/test", async route => {
    testLetters.push(route.request().postDataJSON());
    return route.fulfill({ json: { sent_to: "fixture@example.org", message_id: "9a8b7c6d-5e4f-4a3b-8c1d-0e9f8a7b6c5d" } });
  });

  await page.goto("/admin/api-connections?tab=email");
  const section = page.getByTestId("mail-connection");
  await expect(section).toContainText("eusend-Verbindung");
  const key = section.getByLabel("API-Schlüssel", { exact: true });
  await expect(key).toHaveAttribute("type", "password");
  await expect(section.getByRole("button", { name: "Speichern", exact: true })).toBeDisabled();
  await key.fill("eu_live_fixtureAB12");
  await section.getByLabel("Absender", { exact: true }).fill("zugang@gmed-health.test");
  await section.getByRole("button", { name: "Speichern", exact: true }).click();
  await expect(section.getByRole("status")).toContainText("Verbindung gespeichert");
  expect(saves).toEqual([{ api_key: "eu_live_fixtureAB12", sender: "zugang@gmed-health.test", reply_to: null }]);
  // The key is not shown again and never kept in the browser.
  await expect(section.getByTestId("mail-connection-sender")).toHaveText("zugang@gmed-health.test");
  await expect(section).toContainText("…AB12");
  await expect(section.getByLabel("API-Schlüssel", { exact: true })).toHaveCount(0);
  expect(await page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain("eu_live_fixtureAB12");

  await section.getByTestId("mail-connection-test").click();
  await expect(section.getByRole("status")).toHaveText("Test-E-Mail an fixture@example.org gesendet.");
  expect(testLetters).toEqual([{ to: null, language: "de" }]);
});

test("after the move to eusend the tab keeps the sender and asks for the eusend key", async ({ page }) => {
  await prepare(page);
  // The state migration 20261116150005 leaves: switched off, key dropped,
  // sender and reply-to kept.
  await page.route("**/api/v1/mail/connection", route => route.fulfill({
    json: {
      provider: "eusend",
      configured: false,
      reason_code: "mail_api_key_missing",
      source: "disconnected",
      sender: "zugang@gmed-health.test",
      reply_to: "info@gmed-health.test",
      key_hint: null,
      console_url: "https://console.gmed-health.test",
    },
  }));
  await page.goto("/admin/api-connections?tab=email");
  const section = page.getByTestId("mail-connection");
  await expect(section).toContainText("eusend-Verbindung");
  await expect(section).toContainText("Der E-Mail-Versand läuft jetzt über eusend");
  await expect(section).toContainText("Full access");
  await expect(section.getByLabel("Absender", { exact: true })).toHaveValue("zugang@gmed-health.test");
  await expect(section.getByLabel("Antworten an (optional)", { exact: true })).toHaveValue("info@gmed-health.test");
  await expect(section.getByLabel("API-Schlüssel", { exact: true })).toHaveAttribute("placeholder", "eu_live_…");
  await expect(section.getByRole("link", { name: "eusend-Konto öffnen", exact: true })).toHaveAttribute("href", "https://eusend.dev/overview");
});


for (const lang of ["de", "ru"] as const) {
  test(`central agency defaults and document client form an editable preview workspace in ${lang}`, async ({ page }) => {
    const fixture = await prepare(page);
    await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
    const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
      if (route.request().method() === "POST" || fixture.submissions.length) return route.fallback();
      await route.fulfill({ json: { enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, requests: [], suggested_signers: [client, agency] } });
    });
    await page.goto("/admin/api-connections");
    await page.getByRole("button", { name: tx("Настроить представителей", "Vertretungen einrichten"), exact: true }).click();
    await page.getByLabel(tx("Имя", "Vorname"), { exact: true }).fill(agency.first_name);
    await page.getByLabel(tx("Фамилия", "Nachname"), { exact: true }).fill(agency.last_name);
    await page.getByLabel("E-Mail", { exact: true }).fill(agency.email);
    await page.getByRole("button", { name: tx("Сохранить представителей", "Vertretungen speichern"), exact: true }).click();
    await expect(page.getByText("Max Muster", { exact: true })).toBeVisible();
    expect(fixture.defaultSaves).toEqual([[agency]]);
    await page.reload();
    await expect(page.getByText("Max Muster", { exact: true })).toBeVisible();
    await page.screenshot({ path: `test-results/design-qa/signature-defaults-${lang}-desktop.png` });
    await page.goto(`/documents/${documentId}`);
    const action = page.getByRole("button", { name: `${tx("Электронная подпись", "Elektronische Unterschrift")}: vertrag.pdf`, exact: true });
    await action.click();
    const dialog = page.getByRole("dialog", { name: tx("Электронная подпись", "Elektronische Unterschrift"), exact: true });
    const pdf = dialog.getByRole("img", { name: tx("PDF, страница 1", "PDF, Seite 1"), exact: true });
    await expect(pdf).toHaveAttribute("data-document-id", documentId);
    await expect(pdf).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
    await expect(dialog.getByRole("button", { name: tx("Скачать исходный документ", "Ausgangsdokument herunterladen"), exact: true })).toHaveCount(0);
    await expect(dialog.getByText("Erika Mustermann", { exact: true })).toBeVisible();
    await expect(dialog.getByText("Max Muster", { exact: true })).toBeVisible();
    await expect(dialog.getByLabel(tx("Имя", "Vorname"), { exact: true })).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await action.click();
    await expect(pdf).toBeVisible();
    await page.setViewportSize({ width: 1440, height: 1000 });
    await expect.poll(async () => {
      const left = await pdf.boundingBox();
      const right = await dialog.getByRole("region", { name: tx("Подписание документа", "Dokument unterzeichnen"), exact: true }).boundingBox();
      return !!left && !!right && left.x + left.width <= right.x;
    }).toBe(true);
    await expect(pdf).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
    expect(await pdf.evaluate(canvas => {
      const context = (canvas as HTMLCanvasElement).getContext("2d")!;
      const pixels = context.getImageData(0, 0, (canvas as HTMLCanvasElement).width, (canvas as HTMLCanvasElement).height).data;
      return pixels.some((value, index) => index % 4 !== 3 && value < 180);
    })).toBe(true);
    await dialog.screenshot({ path: `test-results/design-qa/signature-workspace-${lang}-desktop.png` });
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
    await expect(pdf).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
    await dialog.screenshot({ path: `test-results/design-qa/signature-workspace-${lang}-mobile-preview.png` });
    await dialog.getByText("Max Muster", { exact: true }).scrollIntoViewIfNeeded();
    await dialog.screenshot({ path: `test-results/design-qa/signature-workspace-${lang}-mobile.png` });
    await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
    await dialog.getByRole("button", { name: `${tx("Изменить подписанта", "Person bearbeiten")} 1`, exact: true }).click();
    const firstName = dialog.getByLabel(tx("Имя", "Vorname"), { exact: true });
    await firstName.fill("Erika Maria");
    await expect(dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ })).not.toBeChecked();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(firstName).toHaveValue("Erika Maria");
    await dialog.getByRole("button", { name: tx("Готово", "Fertig"), exact: true }).click();
    await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
    await dialog.getByRole("button", { name: tx("Отправить на подпись", "Zur Unterschrift senden"), exact: true }).click();
    await expect.poll(() => fixture.submissions.length).toBe(1);
    expect(fixture.submissions).toEqual([{ signers: [{ ...client, first_name: "Erika Maria" }, agency] }]);
    expect(fixture.defaultSaves).toEqual([[agency]]);
  });
}

test("PDF pages and zoom render without a browser PDF plugin or native iterator and binary helpers", async ({ page }) => {
  await prepare(page);
  await page.addInitScript(() => {
    Reflect.deleteProperty(globalThis, "Iterator");
    Reflect.deleteProperty(Map.prototype, "getOrInsertComputed");
    Reflect.deleteProperty(Uint8Array.prototype, "toBase64");
  });
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  const multipagePdf = readFileSync(new URL("./fixtures/signature-preview-multipage.pdf", import.meta.url));
  await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({ contentType: "application/pdf", body: multipagePdf }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const previous = dialog.getByRole("button", { name: "Vorherige Seite", exact: true });
  const next = dialog.getByRole("button", { name: "Nächste Seite", exact: true });
  const first = dialog.getByRole("img", { name: "PDF, Seite 1", exact: true });
  await expect(first).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
  await expect(previous).toBeDisabled();
  await expect(dialog.getByLabel("PDF zur Unterschrift", { exact: true }).getByText("1 / 2", { exact: true })).toBeVisible();
  // Pages open at 85 % of the width and zoom in 15 % steps; the zoom label resets to page width (df5d4d8e).
  const zoomIn = dialog.getByRole("button", { name: "Vergrößern", exact: true });
  await expect(dialog.getByRole("button", { name: "85%", exact: true })).toBeVisible();
  const defaultWidth = (await first.boundingBox())!.width;
  await zoomIn.click();
  await expect.poll(async () => (await first.boundingBox())?.width ?? 0).toBeGreaterThan(defaultWidth * 1.15);
  await expect(dialog.getByRole("button", { name: "Seitenbreite", exact: true })).toBeVisible();
  const pageWidth = (await first.boundingBox())!.width;
  await next.click();
  await expect(dialog.getByRole("img", { name: "PDF, Seite 2", exact: true })).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
  await expect(next).toBeDisabled();
  await expect(dialog.getByLabel("PDF zur Unterschrift", { exact: true }).getByText("2 / 2", { exact: true })).toBeVisible();
  const second = dialog.getByRole("img", { name: "PDF, Seite 2", exact: true });
  await zoomIn.click();
  // Let the 115 % render finish before resetting, as a reader would.
  await expect.poll(async () => (await second.boundingBox())?.width ?? 0).toBeGreaterThan(pageWidth * 1.1);
  await dialog.getByRole("button", { name: "115%", exact: true }).click();
  await expect(dialog.getByLabel("PDF zur Unterschrift", { exact: true }).getByText("2 / 2", { exact: true })).toBeVisible();
  await expect.poll(async () => Math.round((await second.boundingBox())?.width ?? 0)).toBe(Math.round(pageWidth));
  await previous.click();
  await expect(first).toHaveAccessibleDescription(/GMED.*DEMO SIGNATURE TEST/);
  await expect.poll(async () => Math.round((await first.boundingBox())?.width ?? 0)).toBe(Math.round(pageWidth));
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("quick zoom changes keep the reader on the current page", async ({ page }) => {
  await prepare(page);
  const multipagePdf = readFileSync(new URL("./fixtures/signature-preview-multipage.pdf", import.meta.url));
  await page.route(`**/api/v1/documents/${documentId}/download`, route => route.fulfill({ contentType: "application/pdf", body: multipagePdf }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const counter = dialog.getByLabel("PDF zur Unterschrift", { exact: true });
  const zoomIn = dialog.getByRole("button", { name: "Vergrößern", exact: true });
  const zoomOut = dialog.getByRole("button", { name: "Verkleinern", exact: true });
  await expect(dialog.getByRole("img", { name: "PDF, Seite 1", exact: true })).toHaveAccessibleDescription(/GMED/);
  await dialog.getByRole("button", { name: "Nächste Seite", exact: true }).click();
  await expect(counter.getByText("2 / 2", { exact: true })).toBeVisible();
  // Two zoom changes before the first render finishes used to restore page 1.
  for (let attempt = 0; attempt < 3; attempt += 1) {
    await zoomIn.click();
    await zoomOut.click();
    await expect(dialog.getByRole("img", { name: "PDF, Seite 2", exact: true })).toHaveAccessibleDescription(/GMED/);
    await expect(counter.getByText("2 / 2", { exact: true })).toBeVisible();
  }
});

test("preview failures block sending until a successful retry and completed DEMO hides the new composer", async ({ page }) => {
  const fixture = await prepare(page);
  const signers = [
    { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" },
    { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" },
  ];
  let completed = false;
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, suggested_signers: signers,
    requests: completed ? [{ id: "completed-demo", status: "completed", test_mode: true, signers, evidence: {}, has_report: true, result_document_id: documentId, last_error: null, created_at: document.created_at }] : [],
  } }));
  let previewFailure: "http" | "invalid-pdf" | null = "http";
  await page.route(`**/api/v1/documents/${documentId}/download`, route => previewFailure === "http"
    ? route.fulfill({ status: 503, json: { error: "unavailable" } })
    : previewFailure === "invalid-pdf" ? route.fulfill({ contentType: "application/pdf", body: "not a PDF" }) : route.fallback());
  await page.goto(`/documents/${documentId}`);
  const action = page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true });
  await action.click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(dialog.getByText(/PDF-Datei konnte nicht geladen werden/)).toBeVisible();
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).check();
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await expect(send).toBeDisabled();
  previewFailure = "invalid-pdf";
  await dialog.getByRole("button", { name: "Erneut laden", exact: true }).click();
  await expect(dialog.getByText(/Datei ist leer, beschädigt oder keine PDF/)).toBeVisible();
  await expect(send).toBeDisabled();
  previewFailure = null;
  await dialog.getByRole("button", { name: "Erneut laden", exact: true }).click();
  await expect(dialog.getByRole("img", { name: "PDF, Seite 1", exact: true })).toBeVisible();
  await expect(send).toBeEnabled();
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ }).uncheck();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  completed = true;
  await action.click();
  await expect(dialog.getByText("TEST · PDF und Protokoll gespeichert", { exact: true })).toBeVisible();
  await expect(send).toHaveCount(0);
  await expect(dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ })).toHaveCount(0);
  await dialog.getByRole("button", { name: "Neue Signaturanfrage", exact: true }).click();
  await expect(send).toBeDisabled();
  await expect(dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ })).not.toBeChecked();
  expect(fixture.submissions).toHaveLength(0);
});

for (const lang of ["de", "ru"] as const) {
  test(`recipient checkboxes select one or both for flexible documents in ${lang}`, async ({ page }) => {
    const fixture = await prepare(page);
    await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
    const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
    await page.route(`**/api/v1/documents/${documentId}`, route => route.fulfill({ json: { ...document, generated_template_id: null, art: "manual" } }));
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
      if (route.request().method() === "POST" || fixture.submissions.length) return route.fallback();
      await route.fulfill({ json: { enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, signer_policy: "flexible", ineligible_reason: null, requests: [], suggested_signers: [client, agency] } });
    });
    await page.goto(`/documents/${documentId}`);
    const action = page.getByRole("button", { name: `${tx("Электронная подпись", "Elektronische Unterschrift")}: vertrag.pdf`, exact: true });
    await action.click();
    const dialog = page.getByRole("dialog", { name: tx("Электронная подпись", "Elektronische Unterschrift"), exact: true });
    const clientChoice = dialog.getByRole("checkbox", { name: `${tx("Выбрать подписанта", "Person auswählen")} 1: Erika Mustermann`, exact: true });
    const agencyChoice = dialog.getByRole("checkbox", { name: `${tx("Выбрать подписанта", "Person auswählen")} 2: Max Muster`, exact: true });
    const consent = dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/ });
    const send = dialog.getByRole("button", { name: tx("Отправить на подпись", "Zur Unterschrift senden"), exact: true });
    await expect(clientChoice).toBeChecked();
    await expect(agencyChoice).toBeChecked();
    await expect(dialog.getByText("2 / 2", { exact: true })).toBeVisible();
    await consent.check();
    await expect(send).toBeEnabled();
    await agencyChoice.uncheck();
    await expect(consent).not.toBeChecked();
    await expect(send).toBeDisabled();
    await expect(dialog.getByText("1 / 2", { exact: true })).toBeVisible();
    await consent.check();
    await expect(send).toBeEnabled();
    await clientChoice.uncheck();
    await expect(consent).not.toBeChecked();
    await expect(dialog.getByText("0 / 2", { exact: true })).toBeVisible();
    await consent.check();
    await expect(send).toBeDisabled();
    await clientChoice.check();
    await agencyChoice.check();
    await expect(dialog.getByText("2 / 2", { exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await action.click();
    await clientChoice.uncheck();
    await expect(dialog.getByText("Erika Mustermann", { exact: true })).toBeVisible();
    await expect(dialog.getByText("erika@example.org", { exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(clientChoice).not.toBeChecked();
    await expect(agencyChoice).toBeChecked();
    await consent.check();
    await send.click();
    await expect.poll(() => fixture.submissions.length).toBe(1);
    expect(fixture.submissions).toEqual([{ signers: [agency] }]);
    expect(fixture.defaultSaves).toEqual([]);
    await expect(dialog.getByText(tx("Проверяем отправку — повторно не отправляйте", "Versand wird geprüft – bitte nicht erneut senden"), { exact: true })).toBeVisible();
    await expect(clientChoice).toHaveCount(0);
    await expect(send).toHaveCount(0);
  });
}

for (const lang of ["de", "ru"] as const) {
  for (const template of ["confidentiality_release", "privacy_consents"] as const) {
    test(`${template} requests only the patient-side signature in ${lang}`, async ({ page }) => {
      const fixture = await prepare(page);
      await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
      const tx = (ru: string, de: string) => lang === "de" ? de : ru;
      const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
      const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
      await page.route(`**/api/v1/documents/${documentId}`, route => route.fulfill({
        json: {
          ...document,
          generated_template_id: template,
          art: template,
          compliance_kind: template === "privacy_consents" ? "dsgvo" : "confidentiality_release",
        },
      }));
      await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
        if (route.request().method() === "POST" || fixture.submissions.length) return route.fallback();
        await route.fulfill({ json: {
          enabled: true,
          region: "DE",
          test_mode: true,
          can_send: true,
          can_configure: true,
          signer_policy: "client_only",
          ineligible_reason: null,
          requests: [],
          // The UI also filters a stale server response defensively.
          suggested_signers: [client, agency],
        } });
      });
      await page.goto(`/documents/${documentId}`);
      await page.getByRole("button", {
        name: `${tx("Электронная подпись", "Elektronische Unterschrift")}: vertrag.pdf`,
        exact: true,
      }).click();
      const dialog = page.getByRole("dialog", {
        name: tx("Электронная подпись", "Elektronische Unterschrift"),
        exact: true,
      });
      const clientChoice = dialog.getByRole("checkbox", {
        name: `${tx("Выбрать подписанта", "Person auswählen")} 1: Erika Mustermann`,
        exact: true,
      });
      const consent = dialog.getByRole("checkbox", {
        name: /Ich habe die gespeicherte PDF|Я проверил сохранённый PDF/,
      });
      const send = dialog.getByRole("button", {
        name: tx("Отправить на подпись", "Zur Unterschrift senden"),
        exact: true,
      });

      await expect(dialog.getByText(tx("Подпись пациента", "Unterschrift der Patientenseite"), { exact: true })).toBeVisible();
      await expect(dialog.getByText(tx("Пациент / законный представитель", "Patient/in / gesetzliche Vertretung"), { exact: true })).toBeVisible();
      await expect(clientChoice).toBeChecked();
      await expect(dialog.getByText("1 / 1", { exact: true })).toBeVisible();
      await expect(dialog.getByText("Max Muster", { exact: true })).toHaveCount(0);
      await expect(dialog.getByRole("button", { name: tx("Добавить подписанта", "Person hinzufügen"), exact: true })).toHaveCount(0);
      await consent.check();
      await expect(send).toBeEnabled();
      await send.click();

      await expect.poll(() => fixture.submissions.length).toBe(1);
      expect(fixture.submissions).toEqual([{ signers: [client] }]);
      expect(fixture.defaultSaves).toEqual([]);
    });
  }
}

for (const lang of ["ru", "de"] as const) {
  test(`signature result is previewed automatically and registry status follows the latest request in ${lang}`, async ({ page }) => {
    await prepare(page);
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.addInitScript(language => localStorage.setItem("gmed_lang", language), lang);
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const resultId = "ea3a0c15-792b-4a3a-9a7e-006300000099";
    const otherId = "ea3a0c15-792b-4a3a-9a7e-006300000088";
    let completed = false;
    const summaries: string[][] = [];
    const downloads: string[] = [];
    const person = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
    await page.route("**/api/v1/documents?*", route => route.fulfill({ json: [document, { ...document, id: otherId, original_filename: "second.pdf" }] }));
    await page.route("**/api/v1/documents", route => route.fulfill({ json: [document, { ...document, id: otherId, original_filename: "second.pdf" }] }));
    await page.route("**/api/v1/document-signatures/statuses?*", route => {
      const ids = new URL(route.request().url()).searchParams.get("ids")!.split(",");
      summaries.push(ids);
      return route.fulfill({ json: [{ document_id: documentId, status: completed ? "completed" : "pending", test_mode: true, result_document_id: completed ? resultId : null }] });
    });
    await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
      enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null,
      requests: [{ id: "current", status: completed ? "completed" : "pending", test_mode: true, signers: [person],
        evidence: { signatures: [{ email: person.email, status: completed ? "SIGNED" : "OPEN", signed_at: completed ? document.created_at : null }] },
        has_report: completed, result_document_id: completed ? resultId : null, last_error: null, created_at: "2026-09-06T11:15:29Z" }],
    } }));
    await page.route("**/api/v1/documents/*/download", route => {
      downloads.push(new URL(route.request().url()).pathname);
      return route.fulfill({ contentType: "application/pdf", body: previewPdf });
    });
    await page.goto("/documents");
    const action = page.locator(`[data-document-signature-id="${documentId}"]:visible`);
    await expect(action).toHaveAttribute("data-signature-status", "pending");
    await expect(action).toHaveAttribute("title", `TEST · ${tx("Ожидание подписей", "Unterschriften ausstehend")}`);
    expect(summaries.some(ids => ids.includes(documentId) && ids.includes(otherId))).toBe(true);
    await action.click();
    const dialog = page.getByRole("dialog", { name: tx("Электронная подпись", "Elektronische Unterschrift"), exact: true });
    await expect(dialog.getByText(`DEMO · ${tx("Готов к подписи", "Zur Unterschrift bereit")}`, { exact: true })).toBeVisible();
    await expect(dialog.getByRole("button", { name: tx("Открыть PDF", "PDF öffnen"), exact: true })).toHaveCount(0);
    completed = true;
    await expect(dialog.getByRole("button", { name: tx("Открыть PDF", "PDF öffnen"), exact: true })).toBeVisible({ timeout: 12_000 });
    const versions = dialog.getByLabel(tx("Версия PDF", "PDF-Version"), { exact: true });
    const result = versions.getByRole("button", { name: `TEST · ${tx("Подписанный PDF", "Signiertes PDF")}`, exact: true });
    await expect(result).toHaveAttribute("aria-pressed", "true");
    await expect.poll(() => downloads.includes(`/api/v1/documents/${resultId}/download`)).toBe(true);
    await expect(dialog.getByRole("img", { name: tx("PDF, страница 1", "PDF, Seite 1"), exact: true })).toBeVisible();
    await versions.getByRole("button", { name: tx("Исходный PDF", "Original-PDF"), exact: true }).click();
    await expect(result).toHaveAttribute("aria-pressed", "false");
    await expect.poll(() => downloads.at(-1)).toBe(`/api/v1/documents/${documentId}/download`);
    await dialog.getByRole("button", { name: tx("Открыть PDF", "PDF öffnen"), exact: true }).click();
    await expect(result).toHaveAttribute("aria-pressed", "true");
    const download = page.waitForEvent("download");
    await dialog.getByRole("button", { name: tx("Скачать PDF", "PDF herunterladen"), exact: true }).click();
    expect((await download).suggestedFilename()).toBe("TEST-signed.pdf");
    await expect(dialog.getByRole("img", { name: tx("PDF, страница 1", "PDF, Seite 1"), exact: true })).toBeVisible();
    await dialog.screenshot({ path: `test-results/design-qa/signature-result-${lang}-desktop.png` });
    await page.keyboard.press("Escape");
    await expect(action).toHaveAttribute("data-signature-status", "completed");
    await expect(action).toHaveAttribute("title", `TEST · ${tx("Подписано", "Unterzeichnet")}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await action.click();
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("img", { name: tx("PDF, страница 1", "PDF, Seite 1"), exact: true })).toBeVisible();
    await expect(page.locator("body")).toHaveJSProperty("scrollWidth", 390);
    await dialog.screenshot({ path: `test-results/design-qa/signature-result-${lang}-mobile.png` });
    await page.keyboard.press("Escape");
    await expect(action).toHaveAttribute("data-signature-status", "completed");
    await expect(action).toHaveAttribute("title", `TEST · ${tx("Подписано", "Unterzeichnet")}`);
  });
}

test("a signature dialog reopened while the list reloads after the signature stays open", async ({ page }) => {
  await prepare(page);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.addInitScript(() => localStorage.setItem("gmed_lang", "ru"));
  const resultId = "ea3a0c15-792b-4a3a-9a7e-006300000099";
  const otherId = "ea3a0c15-792b-4a3a-9a7e-006300000088";
  let completed = false;
  let holdList = false;
  let heldLoads = 0;
  let releaseList = () => {};
  const listReleased = new Promise<void>(resolve => { releaseList = resolve; });
  const person = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  // The reload after closing the signed dialog stays pending until released and then
  // brings a second document, so the reloaded list can be told apart.
  const list = async (route: Route) => {
    if (!holdList) return route.fulfill({ json: [document] });
    heldLoads += 1;
    await listReleased;
    await route.fulfill({ json: [document, { ...document, id: otherId, original_filename: "second.pdf" }] });
  };
  await page.route("**/api/v1/documents?*", list);
  await page.route("**/api/v1/documents", list);
  await page.route("**/api/v1/document-signatures/statuses?*", route => route.fulfill({ json: [{ document_id: documentId, status: completed ? "completed" : "pending", test_mode: true, result_document_id: completed ? resultId : null }] }));
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null,
    requests: [{ id: "current", status: completed ? "completed" : "pending", test_mode: true, signers: [person],
      evidence: { signatures: [{ email: person.email, status: completed ? "SIGNED" : "OPEN", signed_at: completed ? document.created_at : null }] },
      has_report: completed, result_document_id: completed ? resultId : null, last_error: null, created_at: "2026-09-06T11:15:29Z" }],
  } }));
  await page.route("**/api/v1/documents/*/download", route => route.fulfill({ contentType: "application/pdf", body: previewPdf }));
  await page.goto("/documents");
  const action = page.locator(`[data-document-signature-id="${documentId}"]:visible`);
  await action.click();
  const dialog = page.getByRole("dialog", { name: "Электронная подпись", exact: true });
  const pdfPage = dialog.getByRole("img", { name: "PDF, страница 1", exact: true });
  await expect(dialog.getByText("DEMO · Готов к подписи", { exact: true })).toBeVisible();
  completed = true;
  await expect(dialog.getByRole("button", { name: "Открыть PDF", exact: true })).toBeVisible({ timeout: 12_000 });
  // Closing the signed dialog reloads the list; the action is clicked again while that
  // reload is still out (CI nightly 2026-12-10: the reopened dialog closed by itself).
  holdList = true;
  await page.keyboard.press("Escape");
  await expect.poll(() => heldLoads).toBeGreaterThan(0);
  await action.click({ timeout: 5_000 });
  await expect(pdfPage).toBeVisible();
  releaseList();
  await expect(page.locator(`[data-document-preview-id="${otherId}"]`).first()).toBeAttached();
  await expect(dialog).toBeVisible();
  await expect(pdfPage).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(action).toHaveAttribute("data-signature-status", "completed");
});

test("an old signed PDF does not hide a newer pending request", async ({ page }) => {
  const fixture = await prepare(page);
  const oldResult = "ea3a0c15-792b-4a3a-9a7e-006300000099";
  const signer = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  const reads: string[] = [];
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null,
    requests: [
      { id: "newer", status: "pending", test_mode: true, signers: [signer], evidence: {}, has_report: false, result_document_id: null, last_error: null, created_at: "2026-09-06T11:15:29Z" },
      { id: "older", status: "completed", test_mode: true, signers: [signer], evidence: {}, has_report: true, result_document_id: oldResult, last_error: null, created_at: document.created_at },
    ],
  } }));
  page.on("request", request => { if (request.url().endsWith("/download")) reads.push(request.url()); });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(dialog.getByRole("region", { name: "Aktuelle Signaturanfrage", exact: true }).getByText("TEST · Unterschriften ausstehend", { exact: true })).toBeVisible();
  await expect(dialog.getByRole("region", { name: "Frühere Signaturanfrage", exact: true })).toBeVisible();
  await expect(dialog.getByLabel("PDF-Version", { exact: true })).toHaveCount(0);
  await expect(dialog.getByRole("img", { name: "PDF, Seite 1", exact: true })).toBeVisible();
  expect(reads.some(url => url.includes(oldResult))).toBe(false);
  await dialog.getByRole("region", { name: "Frühere Signaturanfrage", exact: true }).getByRole("button", { name: "PDF öffnen", exact: true }).click();
  await expect.poll(() => reads.some(url => url.includes(oldResult))).toBe(true);
  expect(fixture.submissions).toHaveLength(0);
});

test("a pending request says whether the signature frames are placed in the document", async ({ page }) => {
  await prepare(page);
  const signer = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  let positions: unknown[] = [{ page: "0", x: 71, y: 120, width: 170, height: 30 }];
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null,
    requests: [{ id: "framed", status: "pending", test_mode: true, signers: [{ ...signer, positions }], evidence: {}, has_report: false, result_document_id: null, last_error: null, created_at: "2026-09-06T11:15:29Z" }],
  } }));
  const open = async () => {
    await page.goto(`/documents/${documentId}`);
    await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
    return page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  };
  await expect((await open()).locator('[data-signature-frames="all"]')).toHaveCount(0);
  positions = [];
  await expect((await open()).locator('[data-signature-frames="none"]')).toContainText("platziert ihre Unterschrift selbst");
});

test("a signed copy opens its actual source, while a new request previews the selected copy", async ({ page }) => {
  const fixture = await prepare(page);
  const originalId = "ea3a0c15-792b-4a3a-9a7e-006300000077";
  const signer = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, suggested_signers: [signer],
    requests: [{ id: "completed", source_document_id: originalId, status: "completed", test_mode: true, signers: [signer], evidence: {}, has_report: true, result_document_id: documentId, last_error: null, created_at: document.created_at }],
  } }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const canvas = dialog.getByRole("img", { name: "PDF, Seite 1", exact: true });
  await expect(canvas).toHaveAttribute("data-document-id", documentId);
  await dialog.getByRole("button", { name: "Original-PDF", exact: true }).click();
  await expect(canvas).toHaveAttribute("data-document-id", originalId);
  await dialog.getByRole("button", { name: "Neue Signaturanfrage", exact: true }).click();
  await expect(canvas).toHaveAttribute("data-document-id", documentId);
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ }).check();
  await expect(dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true })).toBeEnabled();
  expect(fixture.submissions).toHaveLength(0);
});

test("unchecked incomplete recipients retain their selection when another row is removed or added", async ({ page }) => {
  const fixture = await prepare(page);
  const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
  const other = { first_name: "Anna", last_name: "Beispiel", email: "anna@example.org", role: "other" };
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
    if (route.request().method() === "POST" || fixture.submissions.length) return route.fallback();
    await route.fulfill({ json: { enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, requests: [], suggested_signers: [{ first_name: "", last_name: "", email: "", role: "client" }, agency, other] } });
  });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const choice = (index: number) => dialog.getByRole("checkbox", { name: new RegExp(`^Person auswählen ${index}:`) });
  const consent = dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ });
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await choice(1).uncheck();
  await choice(3).uncheck();
  await expect(dialog.getByLabel("Vorname", { exact: true })).toHaveCount(0);
  await consent.check();
  await expect(send).toBeEnabled();
  await dialog.getByRole("button", { name: "Person entfernen 1", exact: true }).click();
  await expect(choice(1)).toBeChecked();
  await expect(choice(2)).not.toBeChecked();
  await expect(consent).not.toBeChecked();
  await dialog.getByRole("button", { name: "Person hinzufügen", exact: true }).click();
  await expect(choice(3)).toBeChecked();
  await consent.check();
  await expect(send).toBeDisabled();
  await choice(3).uncheck();
  await dialog.getByRole("button", { name: "Person entfernen 2", exact: true }).click();
  await expect(choice(1)).toBeChecked();
  await expect(choice(2)).not.toBeChecked();
  await expect(dialog.getByText("1 / 2", { exact: true })).toBeVisible();
  await consent.check();
  await send.click();
  await expect.poll(() => fixture.submissions.length).toBe(1);
  expect(fixture.submissions).toEqual([{ signers: [agency] }]);
});

// QA 2026-10-25, F-F6: adding «Gesetzliche Vertretung / Patientenseite» by hand
// offers the lead's known representatives (the second custody parent) instead
// of an empty row; «Andere Person» still adds an empty one.
test("a hand-added legal representative is picked from the lead's known representatives", async ({ page }) => {
  await prepare(page);
  const stefan = { first_name: "Stefan", last_name: "Beispiel", email: "stefan@example.org", role: "client" };
  const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
  await page.route("**/api/v1/signature-packages/candidates?*", route => route.fulfill({ json: {
    ...candidatesFor(documentId), scope: { patient_id: null, lead_id: "lead-sig-reps" }, suggested_signers: [stefan, agency],
  } }));
  await page.route("**/api/v1/leads/lead-sig-reps/portal-intake", route => route.fulfill({ json: {
    lead_id: "lead-sig-reps",
    representatives: [
      { id: "rep-1", role: "legal_representative", first_name: "Maria", last_name: "Beispiel", email: "maria@example.org" },
      { id: "rep-2", role: "legal_representative", first_name: "Stefan", last_name: "Beispiel", email: "stefan@example.org" },
    ],
  } }));
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
    if (route.request().method() === "POST") return route.fallback();
    await route.fulfill({ json: { enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, requests: [], suggested_signers: [stefan, agency] } });
  });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await expect(dialog.getByRole("checkbox", { name: /^Person auswählen 2:/ })).toBeVisible();
  await dialog.getByRole("button", { name: "Gesetzliche Vertretung / Patientenseite", exact: true }).click();
  const known = dialog.getByRole("group", { name: "Bekannte Vertretungen", exact: true });
  await expect(known.getByRole("button")).toHaveText([/Maria Beispiels*maria@example.org/, "Andere Person"]);
  await known.getByRole("button", { name: /Maria Beispiel/ }).click();
  await expect(known).toHaveCount(0);
  await expect(dialog.getByRole("checkbox", { name: "Person auswählen 3: Maria Beispiel", exact: true })).toBeChecked();
  await expect(dialog.getByLabel("Vorname", { exact: true })).toHaveCount(0);
  // Everyone known is listed: the button adds an empty row at once.
  await dialog.getByRole("button", { name: "Gesetzliche Vertretung / Patientenseite", exact: true }).click();
  await expect(dialog.getByLabel("Vorname", { exact: true })).toHaveCount(1);
});

test("contract recipient validation retains the selection and permits correcting it", async ({ page }) => {
  const fixture = await prepare(page);
  const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  const agency = { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" };
  const rejected: unknown[] = [];
  await page.route("**/api/v1/signature-packages", async route => {
    const body = route.request().postDataJSON();
    if (body.signers.length === 1) {
      rejected.push(legacySubmission(body));
      return route.fulfill({ status: 422, json: { error: "both_contract_parties_required" } });
    }
    return route.fallback();
  });
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
    if (fixture.submissions.length) return route.fallback();
    await route.fulfill({ json: { enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true, ineligible_reason: null, requests: [], suggested_signers: [client, agency] } });
  });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const agencyChoice = dialog.getByRole("checkbox", { name: "Person auswählen 2: Max Muster", exact: true });
  const consent = dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ });
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await agencyChoice.uncheck();
  await consent.check();
  await expect(send).toBeEnabled();
  await send.click();
  await expect(dialog.getByRole("alert")).toHaveText("Verträge benötigen Kunde und Agenturvertretung.");
  await expect(agencyChoice).not.toBeChecked();
  expect(rejected).toEqual([{ signers: [client] }]);
  expect(fixture.submissions).toEqual([]);
  await agencyChoice.check();
  await expect(consent).not.toBeChecked();
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await consent.check();
  await send.click();
  await expect.poll(() => fixture.submissions.length).toBe(1);
  expect(fixture.submissions).toEqual([{ signers: [client, agency] }]);
});

test("a pending package with a signer error keeps the affected recipient visible", async ({ page }) => {
  const fixture = await prepare(page);
  const signers = [
    { first_name: "Erika", last_name: "Muster", email: "erika@example.org", role: "client" },
    { first_name: "Max", last_name: "Muster", email: "max@example.org", role: "agency" },
  ];
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, route => route.fulfill({ json: {
    enabled: true, region: "DE", test_mode: false, can_send: true, ineligible_reason: null, suggested_signers: signers,
    requests: fixture.submissions.length ? [{ id: "signature-fixture", status: "pending", test_mode: false,
      signers, last_error: null, created_at: document.created_at, evidence: { signatures: [
        { email: signers[0].email, status: "OPEN" }, { email: signers[1].email, status: "ERROR" },
      ] } }] : [],
  } }));
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  await dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ }).check();
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await send.click();
  await expect(dialog.locator('[data-signature-signer="error"]')).toContainText("Max Muster");
  await expect(dialog.locator('[data-signature-signer="ready"]')).toContainText("Erika Muster");
  await expect(send).toHaveCount(0);
  await expect(page.getByText("Skribble hat die Signaturanfrage angenommen.", { exact: true })).toHaveCount(0);
  expect(fixture.submissions).toHaveLength(1);
});

test("a rate-limited creation explains the refusal and permits an explicit retry", async ({ page }) => {
  await prepare(page);
  const client = { first_name: "Erika", last_name: "Mustermann", email: "erika@example.org", role: "client" };
  let attempts = 0;
  await page.route("**/api/v1/signature-packages", async route => {
    attempts++;
    return route.fulfill({ status: 202, json: { id: `attempt-${attempts}` } });
  });
  await page.route(`**/api/v1/documents/${documentId}/signature-requests`, async route => {
    return route.fulfill({ json: {
      enabled: true, region: "DE", test_mode: true, can_send: true, can_configure: true,
      ineligible_reason: null, suggested_signers: [client],
      requests: attempts ? [{ id: `attempt-${attempts}`, status: attempts === 1 ? "error" : "pending",
        test_mode: true, signers: [client], evidence: {}, result_document_id: null, has_report: false,
        last_error: attempts === 1 ? "provider_rate_limited" : null, created_at: document.created_at }] : [],
    } });
  });
  await page.goto(`/documents/${documentId}`);
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Elektronische Unterschrift", exact: true });
  const consent = dialog.getByRole("checkbox", { name: /Ich habe die gespeicherte PDF/ });
  const send = dialog.getByRole("button", { name: "Zur Unterschrift senden", exact: true });
  await consent.check();
  await send.click();
  await expect(dialog.getByRole("alert")).toContainText("Es wurden keine Einladungen versendet");
  await expect(consent).not.toBeChecked();
  await expect(send).toBeDisabled();
  expect(attempts).toBe(1);
  await consent.check();
  await send.click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("status").filter({ hasText: /DEMO.*Skribble hat die Signaturanfrage angenommen/ })).toBeVisible();
  await page.getByRole("button", { name: "Elektronische Unterschrift: vertrag.pdf", exact: true }).click();
  await expect(dialog.getByText("TEST · Unterschriften ausstehend", { exact: true })).toBeVisible();
  await expect(send).toHaveCount(0);
  expect(attempts).toBe(2);
});

for (const lang of ["ru", "de"] as const) {
  test(`protected signature evidence shows a localized deletion error and keeps the file in ${lang}`, async ({ page }) => {
    await prepare(page);
    await page.addInitScript(value => localStorage.setItem("gmed_lang", value), lang);
    let deleteAttempts = 0;
    await page.route(`**/api/v1/documents/${documentId}/delete`, route => {
      deleteAttempts++;
      return route.fulfill({ status: 409, json: { error: "document_signature_file_protected", message: "Document belongs to signature evidence" } });
    });
    await page.goto(`/documents/${documentId}`);
    await page.getByRole("button", { name: lang === "de" ? "Datei löschen" : "Удалить файл", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: lang === "de" ? "Datei löschen" : "Удалить файл", exact: true });
    await dialog.getByRole("textbox").fill("Fixture cleanup");
    await dialog.getByRole("button", { name: lang === "de" ? "Datei endgültig löschen" : "Удалить файл окончательно", exact: true }).click();
    await expect(dialog.getByText(lang === "de"
      ? "Diese Datei wurde bereits versendet oder unterschrieben (auch elektronisch) und kann nicht gelöscht werden."
      : "Этот файл уже отправлялся или подписывался (в том числе электронно) и не может быть удалён.", { exact: true })).toBeVisible();
    await expect(dialog).toBeVisible();
    expect(deleteAttempts).toBe(1);
  });
}
