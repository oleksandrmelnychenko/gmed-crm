import { confirm } from "./datev-fixture";
import { expect, test, type Page } from "@playwright/test";

async function prepare(page: Page, role = "billing", lang = "ru") {
  let setup = {
    profile: { company_name: "", consultant_number: "", client_number: "", belege_version: "", modules: ["belege", "belegfreigabe", "bank", "kassenbuch", "auswertungspakete", "liquiditaetsmonitor"], export_service: "unknown" },
    revision: null as string | null, updated_at: null as string | null, connection_status: "not_configured", read_only: true, accounting_writes_enabled: false, last_sync_at: null,
  };
  const writes: string[] = [];
  const datevRequests: string[] = [];
  await page.addInitScript(({ lang }) => {
    localStorage.setItem("gmed_access_token", "datev-demo-test-token");
    localStorage.setItem("gmed_refresh_token", "datev-demo-test-refresh");
    localStorage.setItem("gmed_lang", lang);
  }, { lang });
  page.on("request", (request) => { if (new URL(request.url()).hostname.endsWith("datev.de")) datevRequests.push(request.url()); });
  await page.route("**/api/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    if (route.request().method() !== "GET" && /invoice|document|order|datev/.test(path)) writes.push(path);
    let body: unknown = [];
    if (path === "/admin/datev/setup") {
      if (route.request().method() === "PUT") setup = { ...setup, profile: route.request().postDataJSON().profile, revision: "datev-profile-revision", updated_at: "2026-09-05T20:00:00Z" };
      body = setup;
    }
    if (path === "/admin/datev/connection") body = { configured: false, status: "not_configured", has_tokens: false, accounting_writes_enabled: false, invoice_originals_supported: false };
    if (path === "/me") body = { id: "00000000-0000-0000-0000-000000000001", email: "datev-test@example.com", name: "DATEV tester", role, created_at: "2026-01-01T00:00:00Z" };
    if (path === "/invoices") body = { items: [], total: 0, page: 1, per_page: 25, total_pages: 1 };
    if (path === "/invoices/accounting-ledger") body = { entries: [], monthly: [], year: "2026" };
    await route.fulfill({ contentType: "application/json", body: JSON.stringify(body) });
  });
  return { writes, datevRequests };
}

test("connection stays disconnected and demo never writes or contacts DATEV", async ({ page }) => {
  const { writes, datevRequests } = await prepare(page);
  await page.setViewportSize({ width: 1500, height: 1000 });
  await page.goto("/invoices?source=datev");
  await expect(page.getByRole("heading", { name: "Оригиналы счетов из DATEV" })).toBeVisible();
  // Billing holds datev.read (RBAC capability snapshot): it may open the connection page, not set it up.
  await expect(page.getByRole("button", { name: "Подключение DATEV", exact: true })).toBeVisible();
  await expect(page.getByText("Подключение DATEV настраивает администратор.")).toHaveCount(0);
  await page.getByRole("button", { name: "Открыть демо", exact: true }).click();
  const panel = page.getByTestId("datev-workspace");
  await expect(panel.getByText("Демонстрационные данные.", { exact: false })).toBeVisible();
  await panel.getByRole("button", { name: "DEMO-2026-001", exact: true }).click();
  const invoice = page.getByRole("dialog", { name: /Просмотр счёта DATEV/ });
  await expect(invoice.getByRole("img")).toBeVisible();
  await expect(invoice.getByRole("combobox", { name: "Демо-клиент", exact: true })).toContainText("Alex Muster");
  await expect(invoice.getByRole("button", { name: "Сохранить демо-привязку" })).toBeDisabled();
  await invoice.getByRole("combobox", { name: "Демо-заказ", exact: true }).click();
  await expect(page.getByRole("option", { name: "DEMO-O-1003", exact: true })).toHaveCount(0);
  await page.getByRole("option", { name: "DEMO-O-1001", exact: true }).click();
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await page.screenshot({ path: "test-results/design-qa/datev-invoice-desktop.png", animations: "disabled" });
  await invoice.getByRole("checkbox").check();
  const downloadEvent = page.waitForEvent("download");
  await invoice.getByRole("link", { name: "Скачать демо-PDF" }).click();
  expect((await downloadEvent).suggestedFilename()).toBe("DEMO-2026-001.pdf");
  await invoice.getByRole("button", { name: "Сохранить демо-привязку" }).click();
  await expect(invoice).toHaveCount(0);
  await expect(panel.getByRole("status")).toContainText("Демо-привязка сохранена");
  await panel.getByRole("button", { name: "Обновить демо" }).click();
  // The table also keeps a hidden mobile card list (19ede1ad5): read the visible row.
  await expect(panel.getByRole("row").filter({ hasText: "DEMO-2026-001" }).getByText("Привязан в демо", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Исходящие", exact: true }).click();
  await page.getByRole("button", { name: "Из DATEV", exact: true }).click();
  await panel.getByRole("button", { name: "Демо", exact: true }).click();
  await panel.getByRole("button", { name: "DEMO-2026-001", exact: true }).click();
  await expect(invoice.getByRole("combobox", { name: "Демо-заказ", exact: true })).toContainText("DEMO-O-1001");
  await invoice.getByRole("combobox", { name: "Демо-клиент", exact: true }).click();
  await page.getByRole("option", { name: /Mia Beispiel/ }).click();
  await expect(invoice.getByRole("combobox", { name: "Демо-заказ", exact: true })).not.toContainText("DEMO-O-1001");
  await expect(invoice.getByRole("checkbox")).not.toBeChecked();
  expect(writes).toEqual([]);
  expect(datevRequests).toEqual([]);
});

test("a source tab clicked while the previous switch still renders is not undone", async ({ page }) => {
  await prepare(page);
  await page.setViewportSize({ width: 1500, height: 1000 });
  await page.goto("/invoices?source=datev&datev_mode=demo");
  const panel = page.getByTestId("datev-workspace");
  await expect(panel).toBeVisible();
  // «Из DATEV» follows «Исходящие» a few tasks later, while React still renders the
  // outgoing list (CI nightly 2026-12-10). The URL is read once that render committed:
  // its effects, which wrote the older URL back over the newer click, ran by then.
  await page.evaluate(async () => {
    const workspace = document.querySelector<HTMLElement>('[data-testid="datev-workspace"]')!;
    const tab = (name: string) => [...document.querySelectorAll<HTMLButtonElement>("button[data-workspace-tab]")].find((button) => button.textContent?.trim() === name)!;
    const nextTask = () => new Promise<void>((resolve) => {
      const channel = new MessageChannel();
      channel.port1.onmessage = () => resolve();
      channel.port2.postMessage(null);
    });
    const outgoingCommitted = new Promise<void>((resolve) => {
      const observer = new MutationObserver(() => {
        if (!workspace.hidden) return;
        observer.disconnect();
        resolve();
      });
      observer.observe(workspace, { attributes: true, attributeFilter: ["hidden"] });
      window.setTimeout(() => { observer.disconnect(); resolve(); }, 3_000);
    });
    tab("Исходящие").click();
    for (let hop = 0; hop < 3; hop++) await nextTask();
    tab("Из DATEV").click();
    await outgoingCommitted;
  });
  await expect(page).toHaveURL(/\/invoices\?source=datev$/);
  await expect(panel).toBeVisible();
  await expect(panel.getByRole("button", { name: "Демо", exact: true })).toHaveAttribute("aria-pressed", "false");
});

test("a role without DATEV access is told that an administrator connects DATEV", async ({ page }) => {
  const { writes, datevRequests } = await prepare(page, "patient_manager");
  await page.goto("/invoices?source=datev");
  await expect(page.getByRole("heading", { name: "Оригиналы счетов из DATEV" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Подключение DATEV", exact: true })).toHaveCount(0);
  await expect(page.getByText("Подключение DATEV настраивает администратор.")).toBeVisible();
  await expect(page.locator('a[href="/admin/datev"]')).toHaveCount(0);
  expect(writes).toEqual([]);
  expect(datevRequests).toEqual([]);
});

test("mobile demo supports search, manual assignment and centered dialogs", async ({ page }) => {
  await prepare(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/invoices?source=datev&datev_mode=demo");
  const panel = page.getByTestId("datev-workspace");
  await panel.getByRole("textbox", { name: /Поиск по номеру/ }).fill("no-match");
  await expect(panel.getByText("Счета не найдены", { exact: true }).filter({ visible: true })).toBeVisible();
  await panel.getByRole("button", { name: "Сбросить фильтры" }).click();
  await panel.getByRole("button", { name: "Просмотреть DEMO-2026-003" }).click();
  const dialog = page.getByRole("dialog", { name: /Просмотр счёта DATEV/ });
  await expect(dialog.getByText("Совпадение не найдено.", { exact: false })).toBeVisible();
  await expect(dialog.getByRole("combobox", { name: "Демо-заказ", exact: true })).toBeDisabled();
  await dialog.getByRole("combobox", { name: "Демо-клиент", exact: true }).click();
  await page.getByRole("option", { name: /Mia Beispiel/ }).click();
  await dialog.getByRole("combobox", { name: "Демо-заказ", exact: true }).click();
  await page.getByRole("option", { name: "DEMO-O-1003", exact: true }).click();
  await dialog.getByRole("checkbox").check();
  const rect = await dialog.boundingBox();
  expect(rect).not.toBeNull();
  expect(Math.abs(rect!.x + rect!.width / 2 - 195)).toBeLessThan(2);
  expect(Math.abs(rect!.y + rect!.height / 2 - 422)).toBeLessThan(2);
  await page.screenshot({ path: "test-results/design-qa/datev-invoice-mobile.png", animations: "disabled" });
  await dialog.getByRole("button", { name: "Сохранить демо-привязку" }).click();
  await panel.getByRole("combobox", { name: "Привязка к клиенту", exact: true }).click();
  await page.getByRole("option", { name: "Привязан в демо", exact: true }).click();
  await expect(panel.getByRole("button", { name: "Просмотреть DEMO-2026-003" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Просмотреть DEMO-2026-001" })).toHaveCount(0);
  await page.screenshot({ path: "test-results/design-qa/datev-list-mobile.png", animations: "disabled" });
});

test("German DATEV administration page is separate and links back to invoices", async ({ page }) => {
  await prepare(page, "ceo", "de");
  await page.goto("/admin/datev");
  const screen = page.getByTestId("admin-datev-page");
  await expect(page.getByRole("heading", { name: "DATEV-Verbindung", exact: true })).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator('a[href="/admin/datev"]').first()).toHaveAttribute("aria-current", "page");
  await expect(screen.getByRole("button", { name: "Mit DATEV verbinden", exact: true })).toBeDisabled();
  await page.screenshot({ path: "test-results/design-qa/datev-admin-desktop.png", animations: "disabled" });
  await page.getByRole("button", { name: "DATEV-Rechnungen öffnen", exact: true }).click();
  await page.getByRole("button", { name: "DATEV-Verbindung", exact: true }).click();
  await expect(page).toHaveURL(/\/admin\/datev$/);
  await page.reload();
  await expect(screen).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: "test-results/design-qa/datev-admin-mobile.png", animations: "disabled", fullPage: true });
  await page.getByRole("button", { name: "Demo öffnen" }).click();
  await expect(page).toHaveURL(/invoices\?source=datev&datev_mode=demo/);
  await expect(page.getByTestId("datev-workspace").getByText("GMED Demo · Testunternehmen")).toBeVisible();
  await page.getByRole("button", { name: "DATEV-Daten", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Originalrechnungen aus DATEV" })).toBeVisible();
});

test("DATEV profile persists module choices and does not grant DATEV access", async ({ page }) => {
  const { writes, datevRequests } = await prepare(page, "ceo");
  await page.goto("/admin/datev");
  await expect(page.getByRole("checkbox", { name: /^(Belege online|Belegfreigabe online|Bank online|Kassenbuch online|Auswertungspakete Rechnungswesen online|Liquiditätsmonitor online)$/ })).toHaveCount(6);
  await page.getByRole("textbox", { name: "Название компании", exact: true }).fill("GMED test company");
  await page.getByRole("textbox", { name: "Beraternummer", exact: true }).fill("0012345");
  await expect(page.getByRole("button", { name: "Сохранить профиль" })).toBeDisabled();
  await page.getByRole("textbox", { name: "Mandantennummer", exact: true }).fill("00012");
  await page.getByRole("checkbox", { name: "Kassenbuch online", exact: true }).uncheck();
  await confirm(page, page.locator("main"), "DATEV · Сохранить профиль");
  await expect(page.getByRole("status")).toContainText("Профиль сохранён в GMED");
  await page.reload();
  await expect(page.getByRole("textbox", { name: "Beraternummer", exact: true })).toHaveValue("0012345");
  await expect(page.getByRole("checkbox", { name: "Kassenbuch online", exact: true })).not.toBeChecked();
  await expect(page.getByRole("button", { name: "Подключить через DATEV", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: "Открыть кабинет DATEV", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("официальный кабинет DATEV");
  await page.getByRole("dialog").getByRole("button", { name: "Отмена", exact: true }).click();
  const download = page.waitForEvent("download");
  await confirm(page, page.locator("main"), "DATEV · Скачать список для бухгалтерии");
  expect((await download).suggestedFilename()).toBe("GMED-DATEV-Checkliste.txt");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: "test-results/design-qa/datev-modules-mobile.png", fullPage: true });
  expect(writes).toEqual(["/admin/datev/setup"]);
  expect(datevRequests).toEqual([]);
});

test("DATEV setup handles load failure and stale save without losing the draft", async ({ page }) => {
  await prepare(page, "ceo");
  await page.route("**/api/v1/admin/datev/setup", (route) => route.fulfill({ status: 503, contentType: "application/json", body: '{"error":"unavailable"}' }));
  await page.goto("/admin/datev");
  await expect(page.getByRole("alert").filter({ hasText: /настройки DATEV|Профиль изменён/ })).toContainText("Не удалось загрузить настройки DATEV");
  await expect(page.getByRole("button", { name: "Сохранить профиль" })).toHaveCount(0);
  await page.unroute("**/api/v1/admin/datev/setup");
  await page.getByRole("button", { name: "Загрузить заново" }).click();
  await page.getByRole("textbox", { name: "Название компании", exact: true }).fill("Unsaved draft");
  await page.route("**/api/v1/admin/datev/setup", (route) => route.request().method() === "PUT" ? route.fulfill({ status: 409, contentType: "application/json", body: '{"error":"datev_setup_changed"}' }) : route.fallback());
  await confirm(page, page.locator("main"), "DATEV · Сохранить профиль");
  await expect(page.getByRole("alert").filter({ hasText: /настройки DATEV|Профиль изменён/ })).toContainText("Профиль изменён в другой сессии");
  await expect(page.getByRole("textbox", { name: "Название компании", exact: true })).toHaveValue("Unsaved draft");
});
