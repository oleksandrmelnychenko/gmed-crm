import { expect, test, type Locator, type Page } from "@playwright/test";
import { chooseComboboxOption, pickerSection } from "./helpers";

async function fillDate(scope: Locator, name: string, day: string, month: string, year: string) {
  const group = scope.getByRole("group", { name });
  // The picker chunk loads lazily; its placeholder is read-only until then.
  await expect(group.getByRole("spinbutton", { name: pickerSection.day })).toBeEditable();
  await group.getByRole("spinbutton", { name: pickerSection.day }).fill(day);
  await group.getByRole("spinbutton", { name: pickerSection.month }).fill(month);
  await group.getByRole("spinbutton", { name: pickerSection.year }).fill(year);
  await group.getByRole("spinbutton", { name: pickerSection.year }).press("Tab");
}

// Vaccinations («Impfungen») of the clinical record against a mocked API.
// The mock keeps the entries in memory and computes the overview like the
// server's scheme rule for the diseases used here (basic immunisation
// complete or a booster = vaccinated, fewer doses = incomplete, none =
// unknown, manual status wins). Synthetic data only.

type Entry = Record<string, unknown> & { id: string; disease: string; dose_type: string; vaccinated_on: string };
type Mock = {
  entries: Entry[];
  manual: Record<string, string>;
  posts: { path: string; body: Record<string, unknown> }[];
  uploads: number;
};

const patientId = "patient-vaccination-test";
const CORE = ["tetanus", "diphtheria", "polio", "measles", "hepatitis_b", "covid19"];
const REQUIRED: Record<string, number> = { measles: 2 };

function overview(mock: Mock) {
  const diseases = [...new Set([...CORE, ...mock.entries.map((entry) => entry.disease), ...Object.keys(mock.manual)])];
  return diseases.map((disease) => {
    const doses = mock.entries.filter((entry) => entry.disease === disease);
    const required = REQUIRED[disease] ?? 3;
    const highest = Math.max(0, ...doses.map((dose) => Number(/^primary_(\d)$/.exec(dose.dose_type)?.[1] ?? 0)));
    const primaryDone = doses.some((dose) => dose.dose_type === "booster")
      ? required
      : Math.min(required, Math.max(highest, doses.length));
    const computed = doses.length === 0 ? "unknown" : primaryDone >= required ? "vaccinated" : "incomplete";
    const latest = [...doses].sort((a, b) => b.vaccinated_on.localeCompare(a.vaccinated_on))[0];
    return {
      disease,
      disease_other: null,
      status: mock.manual[disease] ?? computed,
      computed_status: computed,
      manual_status: mock.manual[disease] ?? null,
      dose_count: doses.length,
      primary_done: primaryDone,
      required_doses: required,
      seasonal: false,
      last_vaccinated_on: latest?.vaccinated_on ?? null,
      next_booster_due: (latest?.next_booster_due as string | null) ?? null,
    };
  });
}

async function mount(page: Page, lang: "ru" | "de", options: { edit?: boolean; entries?: Entry[] } = {}) {
  const mock: Mock = { entries: options.entries ?? [], manual: {}, posts: [], uploads: 0 };
  await page.addInitScript((value) => {
    localStorage.setItem("gmed_lang", value);
    localStorage.setItem("gmed_access_token", "vaccinations-test-token");
  }, lang);
  await page.routeWebSocket("**/api/v1/events/ws*", (socket) => socket.close());
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    const base = `/api/v1/patients/${patientId}/vaccinations`;
    if (path === "/api/v1/documents/upload" && request.method() === "POST") {
      mock.uploads += 1;
      await route.fulfill({ contentType: "application/json", body: JSON.stringify({ id: "proof-doc-1" }) });
      return;
    }
    if (path === base && request.method() === "GET") {
      await route.fulfill({
        contentType: "application/json",
        body: JSON.stringify({
          items: mock.entries,
          overview: overview(mock),
          updated_at: mock.entries.length ? "2026-12-09T10:00:00Z" : null,
        }),
      });
      return;
    }
    if (path.startsWith(base) && request.method() === "POST") {
      const body = (request.postDataJSON() ?? {}) as Record<string, unknown>;
      mock.posts.push({ path: path.slice(base.length) || "/", body });
      const updateMatch = path.match(/\/vaccinations\/([^/]+)\/update$/);
      const deleteMatch = path.match(/\/vaccinations\/([^/]+)\/delete$/);
      if (path === `${base}/status`) {
        if (body.status) mock.manual[String(body.disease)] = String(body.status);
        else delete mock.manual[String(body.disease)];
      } else if (updateMatch) {
        mock.entries = mock.entries.map((entry) => entry.id === updateMatch[1] ? { ...entry, ...body } as Entry : entry);
      } else if (deleteMatch) {
        mock.entries = mock.entries.filter((entry) => entry.id !== deleteMatch[1]);
      } else {
        mock.entries = [{
          ...body,
          id: `vacc-${mock.entries.length + 1}`,
          proof_document_name: body.proof_document_id ? "Impfnachweis · impfpass.png" : null,
          created_at: "2026-12-10T09:00:00Z",
          updated_at: "2026-12-10T09:00:00Z",
        } as Entry, ...mock.entries];
      }
      await route.fulfill({ contentType: "application/json", body: JSON.stringify({ ok: true, id: "x" }) });
      return;
    }
    await route.fulfill({ contentType: "application/json", body: "[]" });
  });
  await page.route("**/patient-vaccinations-harness?*", (route) => route.fulfill({ contentType: "text/html", body: `
    <html><head><meta name="viewport" content="width=device-width, initial-scale=1.0">
    <style>#root { overflow-y: auto; }</style></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    import('/tests/e2e/fixtures/patient-vaccinations-harness.tsx');
    </script></body></html>` }));
  await page.goto(`/patient-vaccinations-harness?edit=${options.edit === false ? "false" : "true"}`);
  await expect(page.getByTestId("patient-vaccinations")).toBeVisible();
  return mock;
}

const existing: Entry = {
  id: "vacc-existing",
  disease: "hepatitis_b",
  disease_other: null,
  vaccine_name: "Engerix-B",
  vaccinated_on: "2023-02-10",
  dose_type: "primary_2",
  lot_number: "HB-0042",
  administered_by: "Praxis Synthetisch",
  administered_country: "DE",
  source: "vaccination_card",
  proof_document_id: "doc-old",
  proof_document_name: "Impfpass Seite 3",
  next_booster_due: null,
  note: null,
  created_at: "2023-02-10T10:00:00Z",
  updated_at: "2026-12-09T10:00:00Z",
};

test("German: adds a vaccination with its proof and the overview turns to Geimpft", async ({ page }) => {
  const mock = await mount(page, "de");
  const section = page.getByTestId("patient-vaccinations");
  const tetanusRow = section.getByTestId("vaccination-overview").locator('tr[data-disease="tetanus"]');
  await expect(tetanusRow.getByTestId("vaccination-status")).toHaveText("Unbekannt");
  await expect(section.getByText("Keine Impfungen")).toBeVisible();

  await section.getByRole("button", { name: "Impfung hinzufügen" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Neue Impfung")).toBeVisible();

  // Saving an empty entry names what is missing.
  await dialog.getByRole("button", { name: "Speichern", exact: true }).click();
  await expect(dialog.getByText("Wählen Sie die Erkrankung aus.")).toBeVisible();
  expect(mock.posts).toHaveLength(0);

  await chooseComboboxOption(page, dialog.getByRole("combobox", { name: "Impfung gegen" }), "Tetanus");
  await dialog.getByLabel("Impfstoff / Handelsname").fill("Boostrix");
  await fillDate(dialog, "Impfdatum", "02", "05", "2024");
  await chooseComboboxOption(page, dialog.getByRole("combobox", { name: "Dosis / Typ" }), "Auffrischung");
  await dialog.getByLabel("Chargennummer").fill("AB123");
  await dialog.getByLabel("Impfende Stelle (Praxis oder Klinik)").fill("Praxis Synthetisch");
  await chooseComboboxOption(page, dialog.getByRole("combobox", { name: "Quelle" }), "Impfpass");
  await fillDate(dialog, "Nächste Auffrischung fällig am", "02", "05", "2034");
  await dialog.locator('input[type="file"]').setInputFiles({ name: "impfpass.png", mimeType: "image/png", buffer: Buffer.from("png") });
  await expect(dialog.getByTestId("vaccination-proof")).toContainText("impfpass.png");
  await dialog.getByLabel("Bemerkung").fill("Keine Impfreaktion");
  await dialog.getByRole("button", { name: "Speichern", exact: true }).click();

  await expect(dialog).toBeHidden();
  expect(mock.uploads).toBe(1);
  expect(mock.posts).toHaveLength(1);
  expect(mock.posts[0]).toEqual({
    path: "/",
    body: {
      disease: "tetanus",
      disease_other: null,
      vaccine_name: "Boostrix",
      vaccinated_on: "2024-05-02",
      dose_type: "booster",
      lot_number: "AB123",
      administered_by: "Praxis Synthetisch",
      administered_country: null,
      source: "vaccination_card",
      proof_document_id: "proof-doc-1",
      next_booster_due: "2034-05-02",
      note: "Keine Impfreaktion",
    },
  });
  await expect(tetanusRow.getByTestId("vaccination-status")).toHaveText("Geimpft");
  const entry = section.getByTestId("vaccination-entry");
  await expect(entry).toHaveCount(1);
  await expect(entry).toContainText("02.05.2024");
  await expect(entry).toContainText("Auffrischung");
  await expect(entry).toContainText("Impfpass");
  await expect(section.getByTestId("vaccinations-updated-at")).toContainText("09.12.2026");
});

test("Russian: edits, sets a manual status, opens the proof and deletes", async ({ page }) => {
  const mock = await mount(page, "ru", { entries: [existing] });
  const section = page.getByTestId("patient-vaccinations");
  const hepRow = section.getByTestId("vaccination-overview").locator('tr[data-disease="hepatitis_b"]');
  await expect(hepRow.getByTestId("vaccination-status")).toHaveText("Неполная");
  await expect(hepRow.getByTestId("vaccination-dose-progress")).toHaveText("2/3");

  await section.getByRole("button", { name: "Impfpass Seite 3" }).click();
  expect(await page.evaluate(() => (window as unknown as { __openedDocuments: string[] }).__openedDocuments)).toEqual(["doc-old"]);

  await section.getByRole("button", { name: "Редактировать" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel("Номер партии")).toHaveValue("HB-0042");
  await chooseComboboxOption(page, dialog.getByRole("combobox", { name: "Доза / тип" }), "Базовая иммунизация 3");
  await dialog.getByRole("button", { name: "Сохранить", exact: true }).click();
  await expect(dialog).toBeHidden();
  expect(mock.posts.at(-1)?.path).toBe("/vacc-existing/update");
  expect(mock.posts.at(-1)?.body.dose_type).toBe("primary_3");
  expect(mock.posts.at(-1)?.body.proof_document_id).toBe("doc-old");
  await expect(hepRow.getByTestId("vaccination-status")).toHaveText("Привит");
  await expect(hepRow.getByTestId("vaccination-dose-progress")).toHaveText("3/3");

  const measlesRow = section.getByTestId("vaccination-overview").locator('tr[data-disease="measles"]');
  await chooseComboboxOption(page, measlesRow.getByRole("combobox", { name: "Статус: Корь" }), "Не привит");
  await expect(measlesRow.getByTestId("vaccination-status")).toHaveText("Не привит");
  expect(mock.posts.at(-1)).toEqual({
    path: "/status",
    body: { disease: "measles", disease_other: null, status: "not_vaccinated" },
  });

  await section.getByRole("button", { name: "Удалить" }).click();
  const confirm = page.getByRole("alertdialog").or(page.getByRole("dialog")).last();
  await expect(confirm).toContainText("Удалить прививку?");
  await confirm.getByRole("button", { name: "Удалить", exact: true }).click();
  await expect(section.getByTestId("vaccination-entry")).toHaveCount(0);
  expect(mock.posts.at(-1)?.path).toBe("/vacc-existing/delete");
});

test("closing a changed dialog asks before the input is lost", async ({ page }) => {
  const mock = await mount(page, "de");
  await page.getByRole("button", { name: "Impfung hinzufügen" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Chargennummer").fill("X1");
  await dialog.getByRole("button", { name: "Abbrechen", exact: true }).click();
  const confirm = page.getByRole("alertdialog").or(page.getByRole("dialog")).last();
  await expect(confirm).toContainText("Änderungen verwerfen?");
  await confirm.getByRole("button", { name: "Weiter bearbeiten" }).click();
  await expect(page.getByLabel("Chargennummer")).toHaveValue("X1");
  await page.getByRole("button", { name: "Abbrechen", exact: true }).click();
  await page.getByRole("button", { name: "Verwerfen", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(mock.posts).toHaveLength(0);
});

test("read-only staff see the record without edit controls", async ({ page }) => {
  await mount(page, "de", { edit: false, entries: [existing] });
  const section = page.getByTestId("patient-vaccinations");
  await expect(section.getByTestId("vaccination-entry")).toHaveCount(1);
  await expect(section.getByRole("button", { name: "Impfung hinzufügen" })).toHaveCount(0);
  await expect(section.getByRole("button", { name: "Bearbeiten" })).toHaveCount(0);
  await expect(section.getByRole("combobox")).toHaveCount(0);
  await expect(section.locator('tr[data-disease="hepatitis_b"]').getByTestId("vaccination-status")).toHaveText("Unvollständig");
});
