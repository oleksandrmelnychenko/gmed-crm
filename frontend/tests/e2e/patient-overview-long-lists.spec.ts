import { expect, test } from "@playwright/test";

// Synthetic data: the overview card inside its test harness (also shown in the order).
test("long diagnosis lists open on request, allergies and CAVE stay complete", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.addInitScript(() => {
    localStorage.setItem("gmed_lang", "ru");
    localStorage.setItem("gmed_access_token", "overview-test-token");
  });
  await page.routeWebSocket("**/api/v1/events/ws*", (socket) => socket.close());
  const diagnosis = (index: number, kind = "secondary") => ({ id: `d-${index}`, kind, label: `Diagnose ${index}`, status: "active", treating_none: false });
  const warning = (prefix: string) => Array.from({ length: 12 }, (_, index) => ({ id: `${prefix}-${index}`, label: `${prefix} ${index}` }));
  await page.route("**/api/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    const body = path.endsWith("/clinical") ? {
      allergien: warning("Allergie"), cave: warning("Cave"), medications: [], examinations: [], procedures: [], verlauf: [], narrative: null,
      diagnoses: [...Array.from({ length: 68 }, (_, index) => diagnosis(index + 1)), diagnosis(99, "main")],
    } : [];
    await route.fulfill({ json: body });
  });
  await page.route("**/medication-plan-harness?*", (route) => route.fulfill({ contentType: "text/html", body: `
    <html><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    import('/tests/e2e/fixtures/medication-plan-harness.tsx');
    </script></body></html>` }));
  await page.goto("/medication-plan-harness?view=overview");

  const rows = page.getByText(/^Diagnose \d+$/);
  await expect(rows).toHaveCount(5);
  // The main diagnosis is never among the hidden ones.
  await expect(page.getByText("Diagnose 99", { exact: true })).toBeVisible();
  await expect(page.getByText(/^Allergie \d+$/)).toHaveCount(12);
  await expect(page.getByText(/^Cave \d+$/)).toHaveCount(12);
  await page.screenshot({ path: testInfo.outputPath("collapsed.png") });

  await page.getByRole("button", { name: "Показать ещё 64", exact: true }).click();
  await expect(rows).toHaveCount(69);
  // Collapsible from the heading too, without scrolling past the whole list.
  const collapse = page.getByRole("button", { name: "Свернуть", exact: true });
  await expect(collapse).toHaveCount(2);
  await collapse.first().click();
  await expect(rows).toHaveCount(5);
});
