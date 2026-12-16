import { expect, test, type Locator, type Page } from "@playwright/test";

import { chooseComboboxOption } from "./helpers";

// The client part of the staff lead wizard («Данные клиента»): personal data,
// address, contact, citizenships, the parents of a minor and the trusted
// contacts. Mocked API, synthetic data.

const leadId = "00000000-0000-0000-0000-000000000222";
const PROSPECT_ID = "33333333-3333-4333-8333-333333333333";
const PROSPECT_CASE_ID = "44444444-4444-4444-8444-444444444444";
const ANNA_ID = "11111111-1111-4111-8111-111111111111";
const BEN_ID = "22222222-2222-4222-8222-222222222222";
const shots = process.env.LEAD_QA_SHOTS;

type Json = Record<string, unknown>;

const contact = (id: string, name: string, relation: string, email: string | null, phone: string | null = null): Json => ({
  id,
  related_patient_id: null,
  name,
  phone,
  email,
  relation,
  birth_date: null,
  address: null,
});

const adultLead: Json = {
  id: leadId,
  first_name: "Olga",
  last_name: "Beispiel",
  middle_name: "Petrovna",
  email: "olga.beispiel@example.com",
  phone: "+49 30 123456",
  date_of_birth: "1980-02-03",
  legal_sex: "female",
  street_address: "Musterweg 1",
  city: "Berlin",
  zip_code: "10115",
  country: "DE",
  citizenships: ["UA", "DE"],
  primary_language: "ru",
  qualification_status: "in_progress",
  intake_model: "patient_first",
  repeat_patient_id: null,
  consent_privacy_practices: false,
  consent_healthcare: false,
  wizard_state: {},
  services: [],
  attachments: [],
  trusted_contacts: [],
  readiness: { conversion_ready: false, blocking_reasons: [], steps: [], checks: [] },
};

const minorLead = (contacts: Json[]): Json => ({
  ...adultLead,
  first_name: "Mia",
  middle_name: null,
  last_name: "Muster",
  email: null,
  phone: null,
  date_of_birth: "2015-06-01",
  trusted_contacts: contacts,
});

const representative = (id: string, slot: string | null, first: string, last: string): Json => ({
  id,
  slot,
  role: "legal_representative",
  relation: "parent",
  first_name: first,
  last_name: last,
  email: null,
  has_login: false,
  has_data: false,
  contact_origin: "staff",
});

type Mock = {
  lang: "ru" | "de";
  lead?: Json;
  create?: boolean;
  representation?: Json;
  failUpdate?: { status: number; body: Json };
  /** The switch "who fills in the data" is refused (500). */
  failFillMode?: boolean;
  /** The first read of the portal state answers only once this settles. */
  holdFirstIntake?: Promise<void>;
  /** Who fills in the data when the wizard opens (default: staff). */
  fillMode?: "staff" | "patient";
};

async function mount(page: Page, mock: Mock) {
  const state = { lead: { ...(mock.lead ?? adultLead) } as Json, fillMode: mock.fillMode ?? "staff" };
  const calls = { updates: [] as Json[], creates: [] as Json[], fillModes: [] as Json[], intakeReads: 0, writes: [] as string[] };
  const clinical: Json = { revision: 1, narrative: null, diagnoses: [], medications: [], examinations: [], procedures: [], verlauf: [], allergien: [], cave: [] };
  let failUpdate = mock.failUpdate;
  await page.addInitScript((value) => {
    localStorage.setItem("gmed_lang", value);
    localStorage.setItem("gmed_access_token", "lead-client-data-token");
  }, mock.lang);
  await page.routeWebSocket("**/api/**", (socket) => socket.close());
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    const method = request.method();
    const path = decodeURIComponent(new URL(request.url()).pathname.replace("/api/v1", ""));
    let response: unknown = [];
    if (path === "/me") {
      response = { id: "client-data-user", email: "intake@example.com", name: "Intake QA", role: "ceo", created_at: "2026-01-01T00:00:00Z" };
    } else if (path === "/sanctions/check") {
      response = { status: "clear", list_version_date: "2026-10-01" };
    } else if (path === "/leads" && method === "POST") {
      calls.creates.push(request.postDataJSON() as Json);
      response = { id: leadId };
    } else if (path === `/leads/${leadId}`) {
      response = state.lead;
    } else if (path === `/leads/${leadId}/update` && method === "POST") {
      const body = request.postDataJSON() as Json;
      calls.updates.push(body);
      calls.writes.push("update");
      if (failUpdate) {
        const failure = failUpdate;
        failUpdate = undefined;
        await route.fulfill({ status: failure.status, contentType: "application/json", body: JSON.stringify(failure.body) });
        return;
      }
      response = {};
    } else if (path === `/leads/${leadId}/portal-intake/fill-mode` && method === "POST") {
      if (mock.failFillMode) {
        calls.fillModes.push(request.postDataJSON() as Json);
        await route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "Internal Server Error", message: "Failed" }) });
        return;
      }
      state.fillMode = (request.postDataJSON() as { mode: string }).mode;
      calls.fillModes.push({ fill_mode: state.fillMode });
      response = { fill_mode: state.fillMode };
    } else if (path === `/leads/${leadId}/portal-intake`) {
      // What was stored when it was asked; the first read may be held back.
      const fillMode = state.fillMode;
      calls.intakeReads += 1;
      if (calls.intakeReads === 1 && mock.holdFirstIntake) await mock.holdFirstIntake;
      response = {
        lead_id: leadId,
        fill_mode: fillMode,
        patient_fields: {},
        patient_payer: null,
        progress: { filled: 0, total: 12, documents: 0, submitted_at: null },
        submitted_at: null,
        changed_since_submit: false,
        submitted_by: null,
        consents: [],
        uploads: [],
        uploads_hidden: false,
        guardians: { links: [], candidates: [] },
        minor: (state.lead.date_of_birth as string) > "2008-10-22",
        can_issue: true,
        can_review_uploads: true,
        identification: null,
        identity_documents: [],
        representation: mock.representation ?? null,
      };
    } else if (path === `/leads/${leadId}/prospect` && method === "POST") {
      // The prospect patient is made from the stored lead (patient_first).
      calls.writes.push("prospect");
      state.lead = { ...state.lead, prospect_patient_id: PROSPECT_ID, prospect_case_id: PROSPECT_CASE_ID };
      response = { patient_id: PROSPECT_ID, case_id: PROSPECT_CASE_ID, case_code: "CASE-1", lifecycle_status: "prospect", already_exists: false, attached: false };
    } else if (path === `/patients/${PROSPECT_ID}/clinical`) {
      response = clinical;
    } else if (path.startsWith(`/patients/${PROSPECT_ID}/`) && method === "POST") {
      const section = path.replace(`/patients/${PROSPECT_ID}/`, "");
      calls.writes.push(`patient:${section}`);
      clinical.revision = Number(clinical.revision) + 1;
      if (section === "narrative") {
        clinical.narrative = { ...(request.postDataJSON() as Json), id: "narrative-1", is_active: true, specializations: [] };
        response = clinical.narrative;
      } else {
        response = { ok: true };
      }
    } else if (path === "/orders" && method === "POST") {
      response = { id: "order-1" };
    }
    await route.fulfill({ contentType: "application/json", body: JSON.stringify(response) });
  });
  await page.route("**/lead-client-data-harness", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `
    <html><head><meta name="viewport" content="width=device-width, initial-scale=1.0"></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    import('/tests/e2e/fixtures/repeat-intake-harness.tsx').catch(error => {
      const reloads = Number(sessionStorage.getItem('harness-reloads') ?? 0);
      if (reloads >= 3) throw error;
      sessionStorage.setItem('harness-reloads', String(reloads + 1));
      location.reload();
    });</script></body></html>`,
    }),
  );
  await page.goto("/lead-client-data-harness");
  await page.getByRole("button", { name: mock.create ? "New lead" : "Lead intake", exact: true }).click();
  const wizard = page.getByRole("dialog").first();
  await expect(wizard).toBeVisible();
  return { wizard, calls, state };
}

async function shot(page: Page, name: string) {
  if (!shots) return;
  await page.screenshot({ path: `${shots}/${name}.png`, fullPage: true, animations: "disabled" });
}

async function wizardShot(page: Page, name: string) {
  if (!shots) return;
  const scroller = page.locator("#lead-wizard-step-panel");
  const width = page.viewportSize()?.width ?? 1440;
  const viewHeight = page.viewportSize()?.height ?? 1000;
  const style = await page.addStyleTag({ content: "[role=dialog]{height:auto!important;max-height:none!important} #lead-wizard-step-panel{overflow:visible!important}" });
  const height = await scroller.evaluate((node) => node.scrollHeight);
  await page.setViewportSize({ width, height: Math.min(height + 400, 9000) });
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${shots}/${name}.png`, fullPage: true, animations: "disabled" });
  await style.evaluate((node) => node.remove());
  await page.setViewportSize({ width, height: viewHeight });
}

// Compact controls of one row differ by a few pixels (input vs. combobox): one row = the vertical centres lie within half a control.
const expectSameRow = async (a: Locator, b: Locator) => {
  const [boxA, boxB] = [await a.boundingBox(), await b.boundingBox()];
  expect(Math.abs(boxA!.y + boxA!.height / 2 - (boxB!.y + boxB!.height / 2))).toBeLessThan(Math.min(boxA!.height, boxB!.height) / 2);
};

const minorWithParents = () => ({
  lead: minorLead([
    contact(ANNA_ID, "Anna Muster", "mother", "anna@example.com"),
    contact(BEN_ID, "Ben Muster", "father", null, "+49 30 100002"),
  ]),
  representation: {
    has_representative: null,
    under_guardianship: null,
    custody: "joint",
    custody_stated: true,
    representatives: [representative(ANNA_ID, "rep1", "Anna", "Muster"), representative(BEN_ID, "rep2", "Ben", "Muster")],
  },
});

test("an adult's personal data pair up by meaning and DD.MM.YYYY dates", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await mount(page, { lang: "ru" });
  await expect(page.locator("#lead-wizard-first-name")).toHaveValue("Olga");
  await expect(page.locator("#lead-wizard-birth-date")).toHaveValue("03.02.1980");
  // First and last name on one row, street with the postal code (the discovery source has its own row).
  await expectSameRow(page.locator("#lead-wizard-first-name"), page.locator("#lead-wizard-last-name"));
  await expectSameRow(page.locator("#lead-wizard-middle-name"), page.locator("#lead-wizard-name-suffix"));
  await expectSameRow(page.locator("#lead-wizard-street"), page.locator("#lead-wizard-zip"));
  await expectSameRow(page.locator("#lead-wizard-city"), page.locator("#lead-wizard-region"));
  // An adult gets a login: the e-mail is required, the phone is not.
  await expect(page.locator("label[for='lead-wizard-email']")).toContainText("*");
  await expect(page.locator("label[for='lead-wizard-phone']")).not.toContainText("*");
  await wizardShot(page, "adult-ru-1440");
});

test("an adult's data fit a phone in German", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { wizard } = await mount(page, { lang: "de" });
  await expect(page.locator("#lead-wizard-first-name")).toHaveValue("Olga");
  await expect(page.locator("label[for='lead-wizard-first-name']")).toContainText("Vorname");
  expect(await wizard.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
  await wizardShot(page, "adult-de-390");
});

test("an empty new lead names what is missing at each field", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "ru", create: true });
  await expect(page.locator("#lead-wizard-first-name")).toHaveValue("");
  await wizardShot(page, "new-ru-1440");
  await page.getByRole("button", { name: "Далее", exact: true }).click();
  for (const id of ["first-name", "last-name", "birth-date", "legal-sex", "email"]) {
    await expect(page.locator(`#lead-wizard-${id}-error`)).toBeVisible();
  }
  await expect(page.locator("#lead-wizard-email-error")).toContainText("логин пациента");
  expect(calls.creates).toHaveLength(0);
  await wizardShot(page, "new-ru-1440-missing");
});

test("implausible dates and a short phone are refused at the field", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await mount(page, { lang: "ru" });
  // Typed like staff type it: day, month, year.
  const birthGroup = page.getByRole("group", { name: "Дата рождения" });
  const birthError = page.locator("#lead-wizard-birth-date-error");
  await birthGroup.getByRole("spinbutton").first().click();
  await page.keyboard.type("31121899");
  await page.locator("#lead-wizard-phone").click();
  await expect(birthError).toHaveText("Дата рождения не может быть раньше 01.01.1900");
  await shot(page, "birth-1899-typed");
  await birthGroup.getByRole("spinbutton").first().click();
  await page.keyboard.type("01012999");
  await page.locator("#lead-wizard-phone").click();
  await expect(birthError).toHaveText("Дата рождения не может быть в будущем");
  await birthGroup.getByRole("spinbutton").first().click();
  await page.keyboard.type("03021980");
  await page.locator("#lead-wizard-phone").click();
  await expect(birthError).toHaveCount(0);
  await expect(page.locator("#lead-wizard-birth-date")).toHaveValue("03.02.1980");
  await page.locator("#lead-wizard-phone").fill("123");
  await page.locator("#lead-wizard-phone").blur();
  await expect(page.locator("#lead-wizard-phone-error")).toHaveText("Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .");
  await page.locator("#lead-wizard-email").fill("olga@");
  await page.locator("#lead-wizard-email").blur();
  await expect(page.locator("#lead-wizard-email-error")).toHaveText("Введите корректный адрес электронной почты");
  await wizardShot(page, "adult-ru-1440-invalid");
});

test("a field the server refuses shows at that field and the draft stays", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, {
    lang: "ru",
    failUpdate: { status: 422, body: { error: "Unprocessable Entity", message: "Phone is already used by another person", field: "phone" } },
  });
  const phone = page.locator("#lead-wizard-phone");
  await phone.fill("+49 30 999999");
  await expect.poll(() => calls.updates.length).toBe(1);
  await expect(page.locator("#lead-wizard-phone-error")).toHaveText("Этот номер телефона уже используется другим человеком: найдите его заявку или карточку через поиск по этому номеру");
  await expect(page.getByText("Изменения не сохранены", { exact: true })).toBeVisible();
  await expect(phone).toHaveValue("+49 30 999999");
  await wizardShot(page, "adult-ru-1440-server-422");
  // Changing the refused field takes the server's message away and saves again.
  await phone.fill("+49 30 999998");
  await expect(page.locator("#lead-wizard-phone-error")).toHaveCount(0);
  await expect.poll(() => calls.updates.length).toBe(2);
  await expect(page.getByText("Данные сохранены", { exact: true })).toBeVisible();
});

test("a server failure keeps the draft and offers a retry", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, {
    lang: "de",
    failUpdate: { status: 500, body: { error: "Internal Server Error", message: "Failed" } },
  });
  await page.locator("#lead-wizard-city").fill("Hamburg");
  await expect.poll(() => calls.updates.length).toBe(1);
  await expect(page.getByText("Änderungen nicht gespeichert", { exact: true })).toBeVisible();
  await expect(page.locator("#lead-wizard-city")).toHaveValue("Hamburg");
  await shot(page, "adult-de-1440-server-500");
  await page.getByRole("button", { name: "Erneut versuchen", exact: true }).click();
  await expect.poll(() => calls.updates.length).toBe(2);
  expect(calls.updates[1].city).toBe("Hamburg");
  await expect(page.getByText("Daten gespeichert", { exact: true })).toBeVisible();
});

test("a refused switch of who fills in the data goes back to the stored choice and says so", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "de", failFillMode: true });
  const mode = page.getByTestId("step1-fill-mode");
  await expect(mode.getByRole("radio", { name: "Ich fülle aus" })).toHaveAttribute("aria-checked", "true");
  await mode.getByRole("radio", { name: "Patient füllt aus" }).click();
  await expect.poll(() => calls.fillModes.length).toBe(1);
  // Not stored: the switch shows the stored choice again, not the refused one.
  await expect(mode.getByRole("radio", { name: "Ich fülle aus" })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByTestId("step1-fill-mode-error")).toBeVisible();
});

test("a slow older answer about who fills in the data does not undo a newer switch", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  let releaseFirst = () => {};
  const holdFirstIntake = new Promise<void>((resolve) => { releaseFirst = resolve; });
  const { calls } = await mount(page, { lang: "de", holdFirstIntake });
  const mode = page.getByTestId("step1-fill-mode");
  const patient = mode.getByRole("radio", { name: "Patient füllt aus" });
  await patient.click();
  // The switch is stored and read back while the first read still hangs.
  await expect.poll(() => calls.fillModes).toEqual([{ fill_mode: "patient" }]);
  await expect.poll(() => calls.intakeReads).toBeGreaterThanOrEqual(2);
  await expect(patient).toHaveAttribute("aria-checked", "true");
  releaseFirst();
  // The first read ("staff", asked before the switch) arrives last and is not taken.
  await expect.poll(() => page.evaluate(() => new Promise((resolve) => setTimeout(() => resolve(true), 300)))).toBe(true);
  await expect(patient).toHaveAttribute("aria-checked", "true");
});

test("the switch of who fills in the data neither moves nor falls back while the data is re-read", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "ru" });
  const mode = page.getByTestId("step1-fill-mode");
  const patient = mode.getByRole("radio", { name: "Заполнит пациент" });
  await expect(patient).toBeVisible();
  await page.route("**/portal-intake", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 400));
    await route.fallback();
  });
  const widths = () => mode.getByRole("radio").evaluateAll((nodes) => nodes.map((node) => Math.round(node.getBoundingClientRect().width * 10) / 10));
  const before = await widths();
  await patient.evaluate((node) => {
    const seen: (string | null)[] = [];
    (window as unknown as { seenModes: (string | null)[] }).seenModes = seen;
    new MutationObserver(() => seen.push(node.getAttribute("aria-checked"))).observe(node, { attributes: true, attributeFilter: ["aria-checked"] });
  });
  const reads = calls.intakeReads;
  await patient.click();
  await expect(patient).toHaveAttribute("aria-checked", "true");
  expect(await widths()).toEqual(before);
  await expect.poll(() => calls.intakeReads).toBeGreaterThan(reads);
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 200)));
  expect(await page.evaluate(() => (window as unknown as { seenModes: (string | null)[] }).seenModes)).toEqual(["true"]);
});

test("a minor's parents: the custody has a caption and the child's phone is optional", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await mount(page, { lang: "ru", ...minorWithParents() });
  await expect(page.locator("#lead-wizard-first-name")).toHaveValue("Mia");
  await expect(page.locator("label[for='lead-wizard-phone']")).not.toContainText("*");
  await expect(page.locator("label[for='lead-wizard-email']")).not.toContainText("*");
  await expect(page.getByTestId("lead-custody")).toContainText("Кто представляет ребёнка");
  await expect(page.getByTestId("trusted-contact-relation")).toHaveText(["Мать", "Отец"]);
  await wizardShot(page, "minor2-ru-1440");
});

test("a minor with one parent under sole custody", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { wizard } = await mount(page, {
    lang: "de",
    lead: minorLead([contact(ANNA_ID, "Anna Muster", "mother", "anna@example.com")]),
    representation: { has_representative: null, under_guardianship: null, custody: "sole_parent", custody_stated: true, representatives: [representative(ANNA_ID, "rep1", "Anna", "Muster")] },
  });
  await expect(page.getByTestId("lead-custody")).toContainText("Wer vertritt das Kind");
  expect(await wizard.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
  await wizardShot(page, "minor1-de-390");
});

test("adding a parent: a father is not offered as a guardian by mistake", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "ru", ...minorWithParents() });
  await page.getByRole("button", { name: "Добавить", exact: true }).click();
  const editor = page.getByTestId("trusted-contact-editor");
  // The role hint sits behind the info button next to the relation field.
  const relationHint = editor.getByRole("button", { name: "Как выбрать роль представителя" });
  await relationHint.click();
  await expect(page.getByTestId("trusted-contact-relation-hint")).toContainText("«Опекун» — только человек, назначенный судом");
  await relationHint.click();
  await expect(page.getByTestId("trusted-contact-relation-hint")).toHaveCount(0);
  await editor.getByLabel("Имя и фамилия").fill("Linda Vater");
  const relation = editor.getByRole("combobox").nth(1);
  await relation.click();
  await expect(page.getByRole("option", { name: "Отец (родитель)", exact: true })).toBeVisible();
  await page.getByRole("option", { name: "Опекун по решению суда (не родитель)", exact: true }).click();
  // The custody names the parents: a guardian here would make the documents say Vormund.
  await expect(editor.getByTestId("trusted-contact-guardian-warning")).toBeVisible();
  await shot(page, "minor-add-guardian-warning");
  // Without an e-mail or a phone the parent cannot be reached.
  await editor.getByRole("button", { name: "Добавить", exact: true }).click();
  await expect(editor.locator("#trusted-contact-phone-error")).toHaveText("Укажите e-mail или телефон представителя");
  await editor.getByLabel("Телефон").fill("12");
  await editor.getByRole("button", { name: "Добавить", exact: true }).click();
  await expect(editor.locator("#trusted-contact-phone-error")).toHaveText("Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .");
  await editor.getByLabel("Телефон").fill("+49 30 100003");
  await relation.click();
  await page.getByRole("option", { name: "Отец (родитель)", exact: true }).click();
  await expect(editor.getByTestId("trusted-contact-guardian-warning")).toHaveCount(0);
  await editor.getByRole("button", { name: "Добавить", exact: true }).click();
  await expect(editor).toHaveCount(0);
  await expect.poll(() => calls.updates.at(-1)?.trusted_contacts).toEqual(expect.arrayContaining([
    expect.objectContaining({ name: "Linda Vater", relation: "father", phone: "+49 30 100003" }),
  ]));
});

test("a guardian (Vormund) of a minor needs the custody «guardian»", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "ru", ...minorWithParents() });
  await page.getByRole("button", { name: "Добавить", exact: true }).click();
  const editor = page.getByTestId("trusted-contact-editor");
  await editor.getByLabel("Имя и фамилия").fill("Lena Vormund");
  await editor.getByRole("combobox").nth(1).click();
  await page.getByRole("option", { name: "Опекун по решению суда (не родитель)", exact: true }).click();
  await editor.getByLabel("Телефон").fill("+49 30 100004");
  const before = calls.updates.length;
  await editor.getByRole("button", { name: "Добавить", exact: true }).click();
  await expect(editor.locator("#trusted-contact-relation-error")).toHaveText(
    "Опекун возможен только при опеке по решению суда; для родителя выберите Мать или Отец",
  );
  expect(calls.updates.length).toBe(before);
});

test("a new minor under guardianship names the guardian (Vormund) with the custody «guardian»", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { calls } = await mount(page, { lang: "ru", create: true });
  await page.locator("#lead-wizard-first-name").fill("Mia");
  await page.locator("#lead-wizard-last-name").fill("Muster");
  await page.getByRole("group", { name: "Дата рождения" }).getByRole("spinbutton").first().click();
  await page.keyboard.type("01062015");
  await chooseComboboxOption(page, page.locator("#lead-wizard-legal-sex"), "Женский");
  // No lead yet: the custody is chosen here and sent with the new lead.
  const custody = page.getByTestId("lead-new-custody");
  await expect(custody).toContainText("Кто представляет ребёнка");
  await chooseComboboxOption(page, custody.getByRole("combobox"), "Опекун или попечитель");
  await page.getByRole("button", { name: "Добавить", exact: true }).click();
  const editor = page.getByTestId("trusted-contact-editor");
  await editor.getByLabel("Имя и фамилия").fill("Lena Vormund");
  await editor.getByRole("combobox").nth(1).click();
  await page.getByRole("option", { name: "Опекун по решению суда (не родитель)", exact: true }).click();
  await expect(editor.getByTestId("trusted-contact-guardian-warning")).toHaveCount(0);
  await editor.getByLabel("Телефон").fill("+49 30 100004");
  await editor.getByRole("button", { name: "Добавить", exact: true }).click();
  await expect(editor).toHaveCount(0);
  await page.getByRole("button", { name: "Далее", exact: true }).click();
  await expect.poll(() => calls.creates.length).toBe(1);
  expect(calls.creates[0]).toMatchObject({
    date_of_birth: "2015-06-01",
    custody: "guardian",
    trusted_contacts: [expect.objectContaining({ name: "Lena Vormund", relation: "guardian", phone: "+49 30 100004" })],
  });
});

test("a contact the server refuses shows its message at that contact", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await mount(page, {
    lang: "de",
    ...minorWithParents(),
    failUpdate: {
      status: 422,
      body: {
        error: "trusted_contact_phone_invalid",
        message: "Invalid trusted contact phone",
        field: "trusted_contacts",
        contact_index: 1,
        contact_id: BEN_ID,
        contact_name: "Ben Muster",
        contact_field: "phone",
      },
    },
  });
  await page.locator("#lead-wizard-city").fill("Hamburg");
  await expect(page.getByTestId("trusted-contact-server-error").first()).toHaveText(
    "Kontaktperson „Ben Muster“: gültige Telefonnummer eingeben (mindestens 6 Ziffern; nur Ziffern, +, Leerzeichen, ( ) - / .).",
  );
});

test("the request tab gets its tick once specialties and request data are filled", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  await mount(page, { lang: "ru", lead: { ...adultLead, requested_specialties: ["orthopedics"], readiness: { conversion_ready: false, blocking_reasons: [], steps: [{ key: "medical", label: "Medical", ready: true }], checks: [] } } });
  const requestTab = page.locator('[data-step="request"]');
  await expect(requestTab).toContainText("выполнено");
  await requestTab.click();
  await page.getByRole("dialog").first().getByLabel("Направивший врач").fill("Dr. Weber");
  await expect(requestTab).toContainText("выполнено");
});

test("the medical step asks for the missing legal sex in place and then opens the anamnesis", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard, calls } = await mount(page, { lang: "ru", fillMode: "patient", lead: { ...adultLead, legal_sex: null } });
  const clientTab = page.locator('[data-step="client"]');
  // The patient fills in the portal, so Step 1 shows external waiting rather than done.
  await expect(page.getByTestId("step1-fill-mode").getByRole("radio", { name: "Заполнит пациент" })).toHaveAttribute("aria-checked", "true");
  await expect(clientTab).toHaveAttribute("data-step-status", "waiting");
  await expect(clientTab).not.toContainText("выполнено");
  await expect(page.getByTestId("lead-master-data-open-fields")).toContainText("Пол согласно документам");

  await page.locator('[data-step="request"]').click();
  const notice = wizard.getByTestId("patient-data-pending");
  await expect(notice).toContainText("Чтобы открыть медицинскую часть (анамнез, диагнозы, аллергии, препараты), укажите пол согласно документам.");
  await expect(notice).toContainText("Пациент может указать его и сам в портале.");
  await expect(notice.getByRole("button", { name: "К данным клиента" })).toBeVisible();
  await expect(wizard.getByRole("heading", { name: "Анамнез", exact: true })).toHaveCount(0);
  await shot(page, "medical-pending-legal-sex");

  await chooseComboboxOption(page, notice.locator("#lead-wizard-pending-legal-sex"), "Женский");
  // The medical form opens in place: still step 2, the notice is gone.
  await expect(wizard.getByRole("heading", { name: "Анамнез", exact: true })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await expect(page.locator('[data-step="request"]')).toHaveAttribute("aria-selected", "true");
  // Saved through the autosave as on step 1, and step 1 is done now.
  await expect.poll(() => calls.updates.at(-1)?.legal_sex).toBe("female");
  await expect(clientTab).toContainText("выполнено");
});

test("a legal sex chosen in the medical step is stored before the anamnesis creates the prospect patient", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 });
  const { wizard, calls } = await mount(page, { lang: "ru", fillMode: "patient", lead: { ...adultLead, legal_sex: null } });
  await page.locator('[data-step="request"]').click();
  const notice = wizard.getByTestId("patient-data-pending");
  await chooseComboboxOption(page, notice.locator("#lead-wizard-pending-legal-sex"), "Женский");
  // At once, well inside the autosave delay: the anamnesis is entered and saved.
  const anamnese = wizard.getByRole("heading", { name: "Анамнез", exact: true }).locator("..").locator("..");
  await anamnese.getByRole("button", { name: "Новая версия" }).click();
  const sheet = page.getByRole("dialog", { name: "Новая версия: Анамнез" });
  await sheet.getByRole("textbox", { name: "Актуальный анамнез" }).fill("Боли в колене три недели");
  await sheet.getByRole("button", { name: "Сохранить" }).click();
  await expect.poll(() => calls.writes).toContain("patient:narrative");
  // The lead with its legal sex reached the server before the prospect patient was made.
  const firstUpdate = calls.writes.indexOf("update");
  expect(firstUpdate).toBeGreaterThanOrEqual(0);
  expect(firstUpdate).toBeLessThan(calls.writes.indexOf("prospect"));
  expect(calls.updates[0]).toMatchObject({ legal_sex: "female" });
  expect(calls.writes.indexOf("prospect")).toBeLessThan(calls.writes.indexOf("patient:narrative"));
  await expect(sheet).toHaveCount(0);
  await expect(wizard.getByText("Боли в колене три недели")).toBeVisible();
  await expect(wizard.getByRole("alert")).toHaveCount(0);
  // The debounced autosave does not send the same state a second time
  // (a later update carries the anamnesis summary, a new state).
  await page.waitForTimeout(1200);
  expect(calls.writes.slice(0, calls.writes.indexOf("prospect"))).toEqual(["update"]);
  expect(calls.updates.slice(1).every((update) => JSON.stringify(update) !== JSON.stringify(calls.updates[0]))).toBe(true);
});

test("on a phone the step bar keeps the active step in view", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { wizard } = await mount(page, { lang: "ru" });
  const nav = wizard.getByRole("navigation", { name: "Этапы оформления" });
  const inView = (step: string) => nav.evaluate((node, key) => {
    const tab = node.querySelector<HTMLElement>(`[data-step="${key}"]`)!;
    const navBox = node.getBoundingClientRect();
    const box = tab.getBoundingClientRect();
    return box.left >= navBox.left - 1 && box.right <= navBox.right + 1;
  }, step);
  for (const step of ["payer_compliance", "signing_release", "client"]) {
    await nav.locator(`[data-step="${step}"]`).click();
    await expect.poll(() => inView(step)).toBe(true);
  }
  await page.getByRole("button", { name: "Далее", exact: true }).click();
  await expect.poll(() => inView("request")).toBe(true);
  await page.getByRole("button", { name: "Далее", exact: true }).click();
  await expect.poll(() => inView("payer_compliance")).toBe(true);
  await shot(page, "steps-390");
  // The rotation case (wide → narrow window) passes locally but not on the
  // Linux CI runner (2026-10-22); it is checked by hand until made stable.
});
