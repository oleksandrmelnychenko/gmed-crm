import { expect, test, type Page } from "@playwright/test";

const patientId = "00000000-0000-0000-0000-000000000111";
const leadId = "00000000-0000-0000-0000-000000000222";
const caseId = "00000000-0000-0000-0000-000000000333";
const orderId = "00000000-0000-0000-0000-000000000444";
const allergyId = "00000000-0000-0000-0000-000000000555";

for (const asLead of [false, true]) for (const width of [1440, 390]) test(`wizard can navigate back from the final step without losing its content (${asLead ? "lead" : "repeat"}, ${width}px)`, async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.setViewportSize({ width, height: 1000 });
  const { wizard } = await mount(page, "ru", undefined, false, false, asLead, false, undefined, true);
  if (!asLead) {
    await wizard.getByRole("button", { name: "Далее", exact: true }).click();
    await expect(wizard.getByText("Penicillin", { exact: true })).toBeVisible();
  }
  const tabs = wizard.getByRole("tab");
  for (let index = 0; index < 4; index += 1) {
    await tabs.last().click();
    await expect(wizard.getByRole("button", { name: asLead ? "Создать пациента" : "Завершить обращение", exact: true })).toBeVisible();
    // On a phone the whole wizard dialog scrolls, not the step panel (QA T8-20).
    await wizard.getByRole("tabpanel").evaluate(panel => {
      const scroller = getComputedStyle(panel).overflowY === "visible" ? panel.closest<HTMLElement>(".lead-wizard-dialog") ?? panel : panel;
      scroller.scrollTop = scroller.scrollHeight;
    });
    await tabs.nth(index).click();
    await expect(tabs.nth(index)).toHaveAttribute("aria-selected", "true");
    await expect(wizard.getByRole("tabpanel")).not.toBeEmpty();
    await expect(wizard.getByRole("tabpanel").locator(":scope > fieldset > section").first()).toBeInViewport();
    await expect(wizard.getByRole("heading", { name: "Anna Beispiel", exact: true })).toBeInViewport();
    expect(errors).toEqual([]);
  }
  for (const reason of ["Укажите дату рождения", "Выберите хотя бы одну специализацию", "Подтвердите документ, удостоверяющий личность", "Добавьте в заказ хотя бы одну услугу"]) {
    await tabs.last().click();
    await wizard.getByTestId("completion-blockers").getByRole("button", { name: reason, exact: true }).click();
    await expect(tabs.last()).toHaveAttribute("aria-selected", "false");
    await expect(wizard.getByRole("tabpanel").locator(":scope > fieldset > section").first()).toBeInViewport();
    // On a phone the header scrolls away with the step when the jump goes further down (QA T8-20).
    if (width >= 640) await expect(wizard.getByRole("heading", { name: "Anna Beispiel", exact: true })).toBeInViewport();
    await expect(wizard.getByRole("button", { name: "Назад", exact: true })).toBeInViewport();
    if (reason === "Подтвердите документ, удостоверяющий личность") {
      await expect(wizard.getByRole("heading", { name: "Документ, удостоверяющий личность", exact: true })).toBeInViewport();
      await page.screenshot({ path: `../.tmp/release-audit/wizard-final-step-navigation-${asLead ? "lead" : "repeat"}-${width}.png` });
    }
    expect(errors).toEqual([]);
  }
});

async function mount(page: Page, lang: "ru" | "de" = "ru", failAt?: "attach" | "create" | "clinical" | "order", withNarrative = false, withDocuments = false, asLead = false, convertedLead = false, linkedPatientLifecycle?: "active" | "inactive", readinessNavigation = false) {
  await page.addInitScript(value => {
    localStorage.setItem("gmed_lang", value);
    localStorage.setItem("gmed_access_token", "repeat-intake-test-token");
  }, lang);
  const reviewReads: string[] = [];
  const writes: {path: string; body: Record<string, unknown>}[] = [];
  // Step 1 screens the typed name against the EU sanctions list 700 ms after it
  // changes. Without a lead (lead_id null) `POST /sanctions/check` only reads
  // the list, so it is kept apart from the writes; with a lead the server also
  // screens that lead, which counts as a write.
  const sanctionsChecks: Record<string, unknown>[] = [];
  const history = [
    {id: "00000000-0000-0000-0000-000000000666", case_id: "00000000-0000-0000-0000-000000000777", anamnese_aktuelle: "Previous episode", anamnese_vorgeschichte: "Preserved history", is_active: true, anamnese_at: "2025-01-01T10:00:00Z"},
    {id: "00000000-0000-0000-0000-000000000888", case_id: null, anamnese_aktuelle: "Older episode", is_active: false, anamnese_at: "2024-01-01T10:00:00Z"},
  ];
  let narrative: Record<string, unknown> | null = withNarrative ? {...history[0]} : null;
  let attachAttempts = 0;
  let failureSent = false;
  // A lead with `repeat_patient_id` runs the repeat mode from any entry point
  // (isRepeatIntakeLead), so the ordinary lead opened through "Lead intake" has none.
  let lead: Record<string, unknown> = {
    id: leadId, first_name: "Anna", last_name: "Beispiel", qualification_status: "in_progress",
    intake_model: "patient_first", repeat_patient_id: asLead ? null : patientId, wizard_state: withDocuments && asLead ? {framework_contract_id: "valid-contract"} : {}, services: [], attachments: [],
    ...(convertedLead || linkedPatientLifecycle ? {converted_patient_id: convertedLead ? patientId : null, prospect_patient_id: patientId, prospect_patient_lifecycle: linkedPatientLifecycle ?? "active"} : {}),
    readiness: {conversion_ready: false, blocking_reasons: readinessNavigation ? ["Birth date is missing", "Requested specialty is missing", "Identity document is not verified", "Order needs at least one valid service"] : [], steps: readinessNavigation ? ["master_data", "medical", "service", "documents", "order", "commercial", "release"].map(key => ({key, ready: false})) : [], checks: []},
  };
  let hasOrder = false;
  let passportExpiry = "2020-01-01";
  const reviewContracts = [
    { id: "valid-contract", patient_id: patientId, contract_number: "FC-PREVIOUS", status: "signed", signed_at: "2025-01-01T10:00:00Z", valid_from: "2025-01-01", valid_to: "2030-12-31" },
    { id: "terminated-contract", patient_id: patientId, contract_number: "FC-TERMINATED", status: "terminated", signed_at: "2019-01-01T10:00:00Z", valid_from: "2019-01-01", valid_to: "2020-12-31" },
    { id: "unsigned-contract", patient_id: patientId, contract_number: "FC-UNSIGNED", status: "sent", signed_at: "2025-01-01T10:00:00Z", valid_from: "2025-01-01", valid_to: "2030-09-05" },
  ];
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    const post = route.request().method() === "POST";
    const body = post ? route.request().postDataJSON() as Record<string, unknown> : {};
    if (post && path === "/sanctions/check" && !body.lead_id) sanctionsChecks.push(body);
    else if (post) writes.push({path, body});
    if (!post && path.endsWith("/recheck")) reviewReads.push(path);
    const shouldFail = !failureSent && (
      (failAt === "create" && path === "/leads" && post)
      || (failAt === "clinical" && path.endsWith("/clinical"))
      || (failAt === "order" && path === "/orders" && post)
    );
    if (shouldFail) {
      failureSent = true;
      await route.fulfill({status: 500, contentType: "application/json", body: JSON.stringify({message: "Temporary failure"})});
      return;
    }
    let response: unknown = [];
    if (path === "/leads" && post) response = {id: leadId};
    else if (path === "/me") response = {id: "repeat-intake-user", email: "intake@example.test", name: "Intake QA", role: "ceo", created_at: "2026-01-01T00:00:00Z"};
    else if (path === "/sanctions/check") response = {status: "clear", list_version_date: "2026-10-01"};
    else if (path === `/patients/${patientId}/repeat-intakes`) response = hasOrder ? [{id:leadId,created_at:"2026-09-13T10:00:00Z",concern:"Saved repeat"}] : [];
    else if (path === `/patients/${patientId}/previous-requests`) response = [{id: "00000000-0000-0000-0000-000000000aaa", created_at: "2026-03-01T09:00:00Z", concern: "Knee pain after sports injury", specialties: [], order_number: "A-PREVIOUS-001", date_from: "2026-03-02", date_to: "2026-03-06"}];
    else if (path === `/leads/${leadId}/update`) { lead = {...lead, ...body}; response = {ok: true}; }
    else if (path === `/leads/${leadId}/prospect`) {
      attachAttempts += 1;
      if (failAt === "attach" && attachAttempts === 1) {
        await route.fulfill({status: 500, contentType: "application/json", body: JSON.stringify({message: "Temporary attachment failure"})});
        return;
      }
      lead = {...lead, prospect_patient_id: patientId, prospect_case_id: caseId, prospect_patient_lifecycle: "active"};
      response = {patient_id: patientId, case_id: caseId, attached: true, lifecycle_status: "active"};
    } else if (path === `/leads/${leadId}`) response = {...lead};
    else if (path === "/orders") {
      if (post) hasOrder = true;
      const order = {id: orderId, lead_id: leadId, source_lead_id: leadId, status: "draft", order_number: "O-REPEAT-001", ...(withDocuments ? {date_from: "2030-09-01", date_to: "2030-09-15"} : {})};
      response = post ? order : hasOrder ? [order] : [];
    } else if (path === `/orders/${orderId}`) response = {id: orderId, leistungen: []};
    else if (path === `/cases/${caseId}`) response = {id: caseId, hauptanfragegrund: "", zuweiser: ""};
    else if (path === `/patients/${patientId}/clinical`) response = {
      revision: 0,
      allergien: [{id: allergyId, label: "Penicillin", reaction: "Rash"}], cave: [], diagnoses: [], medications: [],
      narrative, examinations: [], procedures: [], verlauf: [],
    };
    else if (path === `/patients/${patientId}/recheck` && withDocuments) response = {
      requires_recheck: true, passport_expiry: passportExpiry, identity_ready: true, compliance_ready: true,
      confidentiality_release_ready: true, document_pack_ready: true,
      document_alerts: {missing_count: 0, missing_documents: []},
    };
    else if (path === `/patients/${patientId}/update` && post) { passportExpiry = body.passport_expiry as string; response = {ok: true}; }
    else if (path === "/framework-contracts" && new URL(route.request().url()).searchParams.get("patient_id") === patientId && withDocuments) response = reviewContracts;
    else if (path === "/framework-contracts/valid-contract") response = reviewContracts[0];
    else if (path === `/patients/${patientId}/narrative/history`) response = history;
    else if (path === `/patients/${patientId}/narrative` && post) {
      narrative = {...body, id: "00000000-0000-0000-0000-000000000999"};
      response = narrative;
    }
    await route.fulfill({contentType: "application/json", body: JSON.stringify(response)});
  });
  await page.route("**/repeat-intake-harness", route => route.fulfill({contentType: "text/html", body: `
    <html><head><meta name="viewport" content="width=device-width, initial-scale=1.0"></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    // A cold dev server re-optimizes dependencies on the first import and answers
    // "504 Outdated Optimize Dep"; reload like Vite's own client would (its HMR socket
    // may be unavailable in the test browser).
    import('/tests/e2e/fixtures/repeat-intake-harness.tsx').catch(error => {
      const reloads = Number(sessionStorage.getItem('harness-reloads') ?? 0);
      if (reloads >= 3) throw error;
      sessionStorage.setItem('harness-reloads', String(reloads + 1));
      location.reload();
    });</script></body></html>`}));
  await page.goto("/repeat-intake-harness");
  await page.getByRole("button", {name: asLead ? "Lead intake" : "Repeat intake", exact: true}).click();
  return {writes, sanctionsChecks, reviewReads, wizard: page.getByRole("dialog", {name: lang === "ru" ? "Оформление обращения" : "Lead-Aufnahme", exact: true})};
}

test("opening and closing a repeat intake preserves identity and creates nothing", async ({page}) => {
  const {writes, sanctionsChecks, wizard} = await mount(page);
  await expect(wizard.locator('input[name="first_name"]')).toHaveValue("Anna");
  await expect(wizard.locator('input[name="last_name"]')).toHaveValue("Beispiel");
  // The prefilled name is screened once, without a lead to attach the result to.
  await expect.poll(() => sanctionsChecks).toEqual([expect.objectContaining({first_name: "Anna", last_name: "Beispiel", lead_id: null})]);
  await wizard.getByRole("button", {name: "Закрыть", exact: true}).click();
  await expect(wizard).toBeHidden();
  expect(writes).toEqual([]);
});

test("first save attaches the existing patient and displays their clinical warnings", async ({page}) => {
  const {writes, wizard} = await mount(page);
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await expect(wizard.getByText("Penicillin", {exact: true})).toBeVisible();
  expect(writes.filter(item => item.path === "/leads")).toHaveLength(1);
  expect(writes.find(item => item.path.endsWith("/prospect"))?.body.attach_patient_id).toBe(patientId);
  expect(writes.filter(item => item.path === "/patients")).toHaveLength(0);
});

test("the patient file's written-out country is saved as its ISO code", async ({page}) => {
  // The patient file writes the country out; the lead keeps the code (the
  // server's repeat intake stores "UA"), so the first save must not send the name.
  await page.addInitScript(() => {
    (window as typeof window & { repeatIntakePatient?: object }).repeatIntakePatient = { address_country: "Ukraine" };
  });
  const {writes, wizard} = await mount(page);
  await expect(wizard.getByRole("combobox", {name: "Страна проживания"})).toHaveText(/Украина/);
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await expect(wizard.getByText("Penicillin", {exact: true})).toBeVisible();
  expect(writes.find(item => item.path === "/leads")?.body.country).toBe("UA");
  expect(writes.find(item => item.path === `/leads/${leadId}/update`)?.body.country).toBe("UA");
});

test("a failed patient attachment stays unsaved and can be retried without another lead", async ({page}) => {
  const {writes, wizard} = await mount(page, "ru", "attach");
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await expect(wizard.getByText("Изменения не сохранены", {exact: true})).toBeVisible();
  await wizard.getByRole("button", {name: "Повторить", exact: true}).click();
  await expect(wizard.getByText("Данные сохранены", {exact: true})).toBeVisible();
  expect(writes.filter(item => item.path === "/leads")).toHaveLength(1);
  expect(writes.filter(item => item.path.endsWith("/prospect"))).toHaveLength(2);
});

for (const failAt of ["create", "clinical", "order"] as const) {
  test(`initial ${failAt} failure can be retried without losing the patient or draft`, async ({page}) => {
    const {writes, wizard} = await mount(page, "ru", failAt);
    await wizard.locator('input[name="email"]').fill("updated@example.com");
    await wizard.getByRole("button", {name: "Далее", exact: true}).click();
    await expect(wizard.getByText("Изменения не сохранены", {exact: true})).toBeVisible();
    await expect(wizard.locator('input[name="email"]')).toHaveValue("updated@example.com");
    await wizard.getByRole("button", {name: "Повторить", exact: true}).click();
    await expect(wizard.getByText("Данные сохранены", {exact: true})).toBeVisible();
    expect(writes.filter(item => item.path === "/leads")).toHaveLength(failAt === "create" ? 2 : 1);
    expect(writes.filter(item => item.path.endsWith("/prospect"))).toHaveLength(1);
    await wizard.getByRole("tab", {name: /Обращение/}).click();
    await expect(wizard.getByText("Penicillin", {exact: true})).toBeVisible();
  });
}

for (const lang of ["ru", "de"] as const) {
  test(`repeat intake identifies the existing patient and final action in ${lang}`, async ({page}) => {
    await page.setViewportSize({width: lang === "ru" ? 1440 : 390, height: 1000});
    const {writes, wizard} = await mount(page, lang);
    await expect(wizard.getByRole("heading", {name: "Anna Beispiel", exact: true})).toBeVisible();
    await expect(wizard.getByText(/P-REPEAT-001/)).toBeVisible();
    // A repeat intake does not ask the acquisition question of the first intake again.
    await expect(wizard.locator('[name="first_name"]')).toBeVisible();
    await expect(wizard.getByRole("combobox", {name: lang === "ru" ? "Откуда вы о нас узнали?" : "Wie sind Sie auf uns aufmerksam geworden?"})).toHaveCount(0);
    const next = wizard.getByRole("button", {name: lang === "ru" ? "Далее" : "Weiter", exact: true});
    await next.dblclick();
    await expect(wizard.getByText("Penicillin", {exact: true})).toBeVisible();
    expect(writes.filter(item => item.path === "/leads")).toHaveLength(1);
    await wizard.getByRole("tab", {name: lang === "ru" ? /Подписание и завершение/ : /Unterschrift & Abschluss/}).click();
    await expect(wizard.getByRole("button", {name: lang === "ru" ? "Завершить обращение" : "Anfrage abschließen", exact: true})).toBeDisabled();
    await expect(wizard.getByRole("button", {name: lang === "ru" ? "Создать пациента" : "Patient anlegen", exact: true})).toHaveCount(0);
    await page.screenshot({path: `test-results/design-qa/repeat-intake-${lang}-release.png`});
  });
}

test("closing after a changed draft asks for confirmation but reverting the field does not", async ({page}) => {
  const {writes, wizard} = await mount(page);
  await wizard.locator('input[name="email"]').fill("changed@example.com");
  await wizard.getByRole("button", {name: "Закрыть", exact: true}).click();
  const confirmation = page.getByRole("alertdialog");
  await expect(confirmation).toBeVisible();
  await confirmation.getByRole("button", {name: "Отмена", exact: true}).click();
  await wizard.locator('input[name="email"]').fill("anna@example.com");
  await wizard.getByRole("button", {name: "Закрыть", exact: true}).click();
  await expect(wizard).toBeHidden();
  expect(writes).toEqual([]);
});

test("repeat intake loads anamnesis history and edits an older episode as a new version", async ({page}) => {
  const {writes, wizard} = await mount(page, "ru", undefined, true);
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await expect(wizard.getByText("Previous episode", {exact: true})).toBeVisible();
  await wizard.getByRole("button", {name: "Показать историю", exact: true}).click();
  await expect(wizard.getByText("Older episode", {exact: true})).toBeVisible();
  await wizard.getByRole("button", {name: "Скрыть историю", exact: true}).click();
  await wizard.getByRole("button", {name: "Редактировать", exact: true}).filter({hasText: "Редактировать"}).click();
  const editor = page.getByRole("dialog", {name: "Редактировать: Анамнез", exact: true});
  await editor.getByRole("textbox", {name: "Актуальный анамнез"}).fill("New episode concern");
  await editor.getByRole("button", {name: "Сохранить", exact: true}).click();
  await expect(editor).toBeHidden();
  const saved = writes.find(item => item.path === `/patients/${patientId}/narrative`);
  expect(saved?.body).toMatchObject({id: null, case_id: caseId, anamnese_aktuelle: "New episode concern", anamnese_vorgeschichte: "Preserved history"});
  await expect(wizard.getByText("New episode concern", {exact: true})).toBeVisible();
});

test("first save cannot be dismissed halfway through creating the linked records", async ({page}) => {
  const {wizard} = await mount(page);
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/api/v1/leads", async route => {
    await gate;
    await route.fallback();
  });
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await expect(wizard.getByText("Сохранение…", {exact: true})).toBeVisible();
  await expect(wizard.getByRole("button", {name: "Закрыть", exact: true})).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(wizard).toBeVisible();
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  release();
  await expect(wizard.getByText("Penicillin", {exact: true})).toBeVisible();
  await expect(wizard.getByRole("button", {name: "Закрыть", exact: true})).toBeVisible();
});

for (const lang of ["ru", "de"] as const) {
  test(`repeat lead wizard reviews old contracts and explicitly updates passport ${lang}`, async ({page}) => {
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    await page.setViewportSize({width: 1440, height: 1100});
    const {writes, wizard} = await mount(page, lang, undefined, true, true);
    await expect(wizard.getByRole("tab")).toHaveCount(5);
    await wizard.getByRole("button", {name: tx("Далее", "Weiter"), exact: true}).click();
    await expect(wizard.getByText("Previous episode", {exact: true})).toBeVisible();
    await wizard.getByRole("tab", {name: tx("Заказ и проверка", "Auftrag & Prüfung"), exact: false}).click();
    for (const [field, day] of [["program_date_from", "01"], ["program_date_to", "15"]]) {
      const date = wizard.locator(`input[name="${field}"]`).locator("..").getByRole("spinbutton");
      await expect(date).toHaveCount(3);
      await date.nth(0).fill(day!);
      await date.nth(1).fill("09");
      await date.nth(2).fill("2030");
      await date.nth(2).press("Tab");
    }
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await expect(wizard.getByText(tx("Паспорт просрочен", "Reisepass abgelaufen"), {exact: true}).filter({visible: true})).toBeVisible();
    // The patient's latest signed contract is preselected: framework contracts are
    // open-ended until terminated, so the new order attaches to it. Terminated and
    // unsigned contracts cannot be used.
    await expect(wizard.getByRole("row", {name: /FC-PREVIOUS/})).toContainText(tx("Выбран", "Ausgewählt"));
    for (const number of ["FC-TERMINATED", "FC-UNSIGNED"]) {
      await expect(wizard.getByRole("row", {name: new RegExp(number)})).not.toContainText(tx("Выбран", "Ausgewählt"));
    }
    await expect(wizard.getByRole("button", {name: /(?:Использовать договор|Vertrag verwenden): FC-/})).toHaveCount(0);
    await expect.poll(() => writes.some(item => item.path.endsWith("/update") && (item.body.wizard_state as Record<string, unknown>)?.framework_contract_id === "valid-contract")).toBe(true);
    expect(writes.filter(item => item.path === "/framework-contracts" || item.path.includes("/framework-contracts/"))).toEqual([]);
    await wizard.getByRole("button", {name: tx("Обновить срок", "Gültigkeit ändern"), exact: true}).click();
    const group = wizard.getByRole("group", {name: tx("Паспорт действителен до", "Reisepass gültig bis"), exact: true});
    const segments = group.getByRole("spinbutton");
    await segments.nth(0).fill("20");
    await segments.nth(1).fill("12");
    await segments.nth(2).fill("2035");
    await segments.nth(2).press("Tab");
    await wizard.getByRole("button", {name: tx("Сохранить срок в карточке пациента", "Gültigkeit in Patientenakte speichern"), exact: true}).click();
    await expect(wizard.getByText(tx("Паспорт действителен", "Reisepass gültig"), {exact: true}).filter({visible: true})).toBeVisible();
    expect(writes.filter(item => item.path === `/patients/${patientId}/update`).map(item => item.body)).toEqual([{passport_expiry: "2035-12-20"}]);
    await page.screenshot({path: `test-results/design-qa/repeat-lead-documents-${lang}-desktop.png`, animations: "disabled"});
    await page.setViewportSize({width: 390, height: 844});
    expect(await wizard.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
    await expect(wizard.getByRole("button", {name: tx("К подписанию и готовности", "Zu Unterschrift & Abschluss"), exact: true})).toBeInViewport();
    await page.screenshot({path: `test-results/design-qa/repeat-lead-documents-${lang}-mobile.png`, animations: "disabled"});
  });
}

for (const lang of ["ru", "de"] as const) {
  for (const lifecycle of ["new", "active", "inactive", "converted"] as const) test(`ordinary ${lifecycle} lead keeps five stages without patient review ${lang}`, async ({page}) => {
    const tx = (ru: string, de: string) => lang === "de" ? de : ru;
    const {wizard, reviewReads} = await mount(page, lang, undefined, false, false, true, lifecycle === "converted", lifecycle === "active" || lifecycle === "inactive" ? lifecycle : undefined);
    await expect(wizard.getByRole("tab")).toHaveCount(5);
    await wizard.getByRole("tab", {name: tx("Обращение", "Anliegen"), exact: false}).click();
    await expect(wizard.getByRole("heading", {name: tx("Анамнез", "Anamnese"), exact: true})).toBeVisible();
    await wizard.getByRole("tab", {name: tx("Заказ и документы", "Auftrag & Dokumente"), exact: false}).click();
    await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
    await expect(wizard.getByText(tx("Проверка документов пациента", "Patientendokumente prüfen"), {exact: true})).toHaveCount(0);
    await expect(wizard.getByRole("tab", {name: tx("Заказ и проверка", "Auftrag & Prüfung"), exact: false})).toHaveCount(0);
    expect(reviewReads).toEqual([]);
  });
}


test("lead entry preserves an already selected patient contract without starting document review", async ({page}) => {
  const {wizard, reviewReads, writes} = await mount(page, "ru", undefined, false, true, true, false, "active");
  await wizard.getByRole("tab", {name: /Заказ и документы/}).click();
  await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
  await expect(wizard.getByText(/Используется подписанный договор.*FC-PREVIOUS/)).toBeVisible();
  await expect(wizard.locator("#lead-contract-valid-from")).toHaveValue("01.01.2025");
  await expect(wizard.locator("#lead-contract-valid-from")).toBeDisabled();
  await expect(wizard.getByText("Сохранённые договоры пациента", {exact: true})).toHaveCount(0);
  expect(reviewReads).toEqual([]);
  expect(writes.filter(item => item.path.startsWith("/framework-contracts"))).toEqual([]);
});


test("saved repeat is resumed through the patient entry without creating another record", async ({page}) => {
  const {writes,wizard}=await mount(page);
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  await expect(wizard.getByText("Данные сохранены",{exact:true})).toBeVisible();
  await wizard.getByRole("button",{name:"Закрыть",exact:true}).click();
  await expect(wizard).toBeHidden();
  // The only saved repeat draft is resumed directly, without a picker choice.
  await page.getByRole("button",{name:"Repeat intake",exact:true}).click();
  await expect(wizard).toBeVisible();
  await expect(page.getByRole("dialog",{name:"Повторное обращение",exact:true})).toHaveCount(0);
  await wizard.getByRole("tab",{name:/Обращение/}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  expect(writes.filter(x=>x.path==="/leads")).toHaveLength(1);
});

test("saved repeat drafts can be removed from the picker", async ({page}) => {
  const {wizard} = await mount(page);
  await wizard.getByRole("button", {name: "Закрыть", exact: true}).click();

  const firstLeadId = "00000000-0000-0000-0000-000000000901";
  const secondLeadId = "00000000-0000-0000-0000-000000000902";
  let drafts = [
    {id: firstLeadId, created_at: "2026-09-12T10:00:00Z", concern: "First saved draft"},
    {id: secondLeadId, created_at: "2026-09-10T10:00:00Z", concern: null},
  ];
  const discarded: {path: string; body: Record<string, unknown>}[] = [];

  await page.route(`**/api/v1/patients/${patientId}/repeat-intakes`, route =>
    route.fulfill({contentType: "application/json", body: JSON.stringify(drafts)}),
  );
  await page.route("**/api/v1/leads/*/failed-flow", async route => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    const body = route.request().postDataJSON() as Record<string, unknown>;
    discarded.push({path, body});
    drafts = drafts.filter(item => !path.includes(item.id));
    await route.fulfill({contentType: "application/json", body: "{}"});
  });

  await page.getByRole("button", {name: "Repeat intake", exact: true}).click();
  const picker = page.getByRole("dialog", {name: "Повторное обращение", exact: true});
  // The picker renders the drafts as a table, and as cards only on a phone (19ede1ad5).
  const draftList = picker.getByRole("table");
  await expect(draftList.getByText("First saved draft", {exact: true})).toBeVisible();
  await picker.getByRole("button", {name: "Удалить черновик: First saved draft", exact: true}).click();

  const confirmation = page.getByRole("dialog", {name: "Удалить черновик?", exact: true});
  await confirmation.getByRole("button", {name: "Отмена", exact: true}).click();
  await expect(draftList.getByText("First saved draft", {exact: true})).toBeVisible();
  expect(discarded).toEqual([]);

  await picker.getByRole("button", {name: "Удалить черновик: First saved draft", exact: true}).click();
  await confirmation.getByRole("button", {name: "Удалить черновик", exact: true}).click();
  await expect(picker.getByText("First saved draft", {exact: true})).toHaveCount(0);
  await expect(draftList.getByText("Черновик обращения", {exact: true})).toBeVisible();
  expect(discarded).toEqual([{
    path: `/leads/${firstLeadId}/failed-flow`,
    body: {resolution: "archive", reason: "draft_discarded"},
  }]);

  await picker.getByRole("button", {name: "Удалить черновик: Черновик обращения", exact: true}).click();
  await confirmation.getByRole("button", {name: "Удалить черновик", exact: true}).click();
  await expect(picker.getByText("Сохранённых черновиков нет.", {exact: true})).toBeVisible();
  expect(discarded.map(item => item.path)).toEqual([
    `/leads/${firstLeadId}/failed-flow`,
    `/leads/${secondLeadId}/failed-flow`,
  ]);
});

test("uncertain first save retries the same durable creation key",async({page})=>{
  const {wizard}=await mount(page);
  const requests:Record<string,unknown>[]=[];
  await page.route("**/api/v1/leads",route=>{
    if(route.request().method()!=="POST") return route.fallback();
    requests.push(route.request().postDataJSON());
    return requests.length===1 ? route.abort("connectionreset") : route.fallback();
  });
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Изменения не сохранены",{exact:true})).toBeVisible();
  await wizard.getByRole("button",{name:"Повторить",exact:true}).click();
  await expect(wizard.getByText("Данные сохранены",{exact:true})).toBeVisible();
  expect(requests).toHaveLength(2);expect(requests[0].creation_key).toBeTruthy();
  expect(requests[0].creation_key).toEqual(requests[1].creation_key);
  expect(requests[0].repeat_patient_id).toBe(patientId);
});

test("viewing completion never rewrites existing clinical data",async({page})=>{
  const {writes,wizard}=await mount(page);
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  await wizard.locator("#lead-wizard-concern").fill("Synthetic repeat concern");
  await wizard.getByRole("tab",{name:/Подписание и завершение/}).click();
  await expect(wizard.getByRole("tab",{name:/Подписание и завершение/})).toHaveAttribute("aria-selected","true");
  expect(writes.filter(x=>x.path.startsWith(`/patients/${patientId}/`))).toEqual([]);
  expect(writes.filter(x=>x.path.endsWith("/intake"))).toEqual([]);
});

test("removing an allergy sends its explicit id and snapshot revision",async({page})=>{
  const {wizard}=await mount(page);let deleted=false;let savedUrl="";
  await page.route(`**/api/v1/patients/${patientId}/clinical-warnings*`,async route=>{
    const body=route.request().postDataJSON();
    if(body.kind==="allergie"){savedUrl=route.request().url();deleted=true;}
    await route.fulfill({contentType:"application/json",body:'{"ok":true}'});
  });
  await page.route(`**/api/v1/patients/${patientId}/clinical`,route=> deleted
    ?route.fulfill({contentType:"application/json",body:JSON.stringify({revision:1,allergien:[],cave:[],diagnoses:[],medications:[],narrative:null})})
    :route.fallback());
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  const section=wizard.locator("section").filter({has:page.locator("header").filter({hasText:"Аллергии"})}).last();
  await section.getByRole("button",{name:"Удалить",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toHaveCount(0);
  const query=new URL(savedUrl).searchParams;
  expect(query.get("remove_ids")).toBe(allergyId);expect(query.get("expected_revision")).toBe("0");expect(query.get("operation_id")).toBeTruthy();
});


test("clinical retry after a committed save and failed reload reuses the operation key", async ({page}) => {
  const {wizard}=await mount(page);
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  let saved: Record<string,unknown>[]=[]; let failReload=true;
  const urls:string[]=[];
  await page.route(`**/api/v1/patients/${patientId}/clinical-warnings*`, async route=>{
    urls.push(route.request().url());
    saved=route.request().postDataJSON().items.map((item:Record<string,unknown>)=>({...item,id:item.id || "00000000-0000-0000-0000-000000000991"}));
    await route.fulfill({contentType:"application/json",body:'{"ok":true}'});
  });
  await page.route(`**/api/v1/patients/${patientId}/clinical`,route=>{
    if(failReload){failReload=false;return route.abort("connectionreset");}
    return route.fulfill({contentType:"application/json",body:JSON.stringify({revision:1,allergien:saved,cave:[],diagnoses:[],medications:[],narrative:null})});
  });
  const section=wizard.locator("section").filter({has:page.locator("header").filter({hasText:"Аллергии"})}).last();
  await section.getByRole("button",{name:"Добавить",exact:true}).click();
  const editor=page.getByRole("dialog",{name:"Добавить: Аллергии",exact:true});
  // Allergies are added by category since aa9089829; a medication allergy needs its name.
  await editor.getByRole("checkbox",{name:/^Медикаменты/}).check();
  await editor.getByPlaceholder("Напр.: Пенициллин, Аспирин",{exact:true}).fill("Synthetic new allergy");
  await editor.getByRole("button",{name:"Сохранить",exact:true}).click();
  await expect.poll(()=>urls.length).toBe(1);
  await expect(editor.getByRole("button",{name:"Сохранить",exact:true})).toBeEnabled();
  await editor.getByRole("button",{name:"Сохранить",exact:true}).click();
  await expect(editor).toBeHidden();
  expect(urls).toHaveLength(2);
  expect(new URL(urls[0]).search).toEqual(new URL(urls[1]).search);
  await expect(wizard.getByText("Synthetic new allergy",{exact:true})).toBeVisible();
  // Medication allergies are listed first (aa9089829), so the new one is found by its text.
  await section.getByTestId("allergy-row-critical").filter({hasText:"Synthetic new allergy"}).getByRole("button",{name:"Редактировать",exact:true}).click();
  const editAgain=page.getByRole("dialog",{name:"Редактировать: Аллергии",exact:true});
  await editAgain.getByPlaceholder("Сыпь, отёк",{exact:true}).fill("Synthetic update");
  await editAgain.getByRole("button",{name:"Сохранить",exact:true}).click();
  await expect(editAgain).toBeHidden();
  expect(saved).toHaveLength(2);
  expect(saved.find(item=>item.reaction==="Synthetic update")).toEqual(expect.objectContaining({id:"00000000-0000-0000-0000-000000000991",label:"Synthetic new allergy"}));
  expect(saved.find(item=>item.label==="Penicillin")?.id).toBe(allergyId);
  expect(new URL(urls[2]).searchParams.get("expected_revision")).toBe("1");
});

test("a clinical conflict requires a fresh record before another save", async ({page})=>{
  const {wizard}=await mount(page);
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
  let writes=0;
  await page.route(`**/api/v1/patients/${patientId}/clinical-warnings*`,route=>{
    writes++;
    return route.fulfill({status:409,contentType:"application/json",body:'{"message":"Clinical data changed"}'});
  });
  const section=wizard.locator("section").filter({has:page.locator("header").filter({hasText:"Аллергии"})}).last();
  await section.getByRole("button",{name:"Удалить",exact:true}).click();
  await expect.poll(()=>writes).toBe(1);
  await expect(section.getByRole("button",{name:"Удалить",exact:true})).toBeEnabled();
  await section.getByRole("button",{name:"Удалить",exact:true}).click();
  await expect(section.getByRole("button",{name:"Удалить",exact:true})).toBeEnabled();
  expect(writes).toBe(1);
  await expect(wizard.getByText("Penicillin",{exact:true})).toBeVisible();
});

test("a role without clinical access can continue repeat administration", async ({page})=>{
  const {wizard,writes}=await mount(page);
  await page.route(`**/api/v1/patients/${patientId}/clinical`,route=>route.fulfill({status:403,contentType:"application/json",body:'{"message":"Forbidden"}'}));
  await wizard.getByRole("button",{name:"Далее",exact:true}).click();
  await expect(wizard.getByText(/У вашей роли нет доступа к медицинской карте/)).toBeVisible();
  await wizard.getByRole("tab",{name:/Оплата и проверки/}).click();
  await expect(wizard.getByRole("tab",{name:/Оплата и проверки/})).toHaveAttribute("aria-selected","true");
  expect(writes.filter(item=>item.path.startsWith(`/patients/${patientId}/`))).toEqual([]);
});

test("repeat intake offers earlier reasons and copies one into the required field", async ({page}) => {
  const {wizard} = await mount(page);
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  const previous = wizard.getByRole("region", {name: "Предыдущие обращения"});
  await expect(previous.getByText("Knee pain after sports injury", {exact: true})).toBeVisible();
  await expect(previous.getByText(/A-PREVIOUS-001 · 02\.03\.2026 – 06\.03\.2026/)).toBeVisible();
  await previous.getByRole("button", {name: "Взять причину обращения от 01.03.2026"}).click();
  await expect(wizard.locator("#lead-wizard-concern")).toHaveValue("Knee pain after sports injury");
  await expect(previous.getByRole("button", {name: "Взять причину обращения от 01.03.2026"})).toBeDisabled();
  await expect(previous.getByText("Уже в поле", {exact: true})).toBeVisible();
});

test("document review shows that consents of this request are still missing", async ({page}) => {
  const {wizard} = await mount(page, "ru", undefined, false, true);
  await wizard.getByRole("button", {name: "Далее", exact: true}).click();
  await wizard.getByRole("tab", {name: /Заказ и проверка/}).click();
  await wizard.getByTestId("lead-wizard-order-subtab-docs").click();
  await expect(wizard.getByText("Согласия в этом обращении", {exact: true}).first()).toBeVisible();
  await expect(wizard.getByText("Не отмечены: согласия из карточки не переносятся", {exact: true}).first()).toBeVisible();
  await expect(wizard.getByTestId("repeat-consent-note")).toBeVisible();
  await wizard.getByRole("button", {name: "Отметить согласия", exact: true}).first().click();
  await expect(page.locator("#lead-wizard-privacy-consent")).toBeFocused();
  // With the privacy notice ticked the note names only the missing consent
  // (QA 2026-10-12 B3-01), never "not ticked" for both.
  await page.locator("#lead-wizard-privacy-consent").check();
  await expect(wizard.getByTestId("repeat-consent-note")).toContainText(
    "ещё не отмечено: согласие на обработку медицинских данных",
  );
});

test("a lead without consent shows when it will be deleted automatically", async ({page}) => {
  const {wizard} = await mount(page, "ru", undefined, false, false, true);
  const countdown = wizard.locator("[data-lead-retention-countdown]");
  await expect(wizard.locator('input[name="first_name"]')).toHaveValue("Anna");
  await expect(countdown).toHaveCount(0);

  const lead = await page.evaluate(
    id => fetch(`/api/v1/leads/${id}`, {headers: {Authorization: "Bearer repeat-intake-test-token"}}).then(response => response.json()),
    leadId,
  );
  const deadline = new Date(Date.now() + 2 * 86_400_000 - 60_000).toISOString();
  await page.route(`**/api/v1/leads/${leadId}`, route =>
    route.fulfill({contentType: "application/json", body: JSON.stringify({...lead, retention_deadline_at: deadline})}),
  );
  await wizard.getByRole("button", {name: "Обновить", exact: true}).click();
  // The full sentence of 2026-10-23: date, days left and what stops it.
  const [year, month, day] = new Intl.DateTimeFormat("en-CA", {timeZone: "Europe/Berlin"}).format(new Date(deadline)).split("-");
  await expect(countdown).toContainText(`Лид будет удалён ${day}.${month}.${year} (через 2 дн.), пока не подписан ни один документ.`);
  await expect(countdown).toHaveAttribute("title", /автоматически удаляется вместе со всеми документами/);
});
