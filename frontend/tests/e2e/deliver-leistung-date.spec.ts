import { expect, test } from "@playwright/test";

import { pickerValueInput } from "./helpers";

// QA 2026-11-30 E-1: «Дата оказания» showed a typed future day while the
// request sent the previous valid date, without a word. A refused date is
// named at the field and nothing is sent; a valid day is sent as shown.
test("a future service day is refused at the field and never sent as another day", async ({ page }) => {
  const sent: unknown[] = [];
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    if (request.method() === "POST" && request.url().includes("/service-date")) {
      sent.push(request.postDataJSON());
      return route.fulfill({ status: 200, contentType: "application/json", body: "{}" });
    }
    return route.abort();
  });
  await page.route("**/__deliver-date-qa", (route) => route.fulfill({
    contentType: "text/html",
    body: `<html><meta name="viewport" content="width=device-width, initial-scale=1"><div id="root"></div><script type="module">
      import RefreshRuntime from '/@react-refresh';
      RefreshRuntime.injectIntoGlobalHook(window);
      window.$RefreshReg$ = () => {};
      window.$RefreshSig$ = () => (type) => type;
      window.__vite_plugin_react_preamble_installed__ = true;
      await import('/tests/e2e/fixtures/deliver-leistung-dialog.tsx');
    </script></html>`,
  }));
  await page.goto("/__deliver-date-qa");

  const dialog = page.getByTestId("deliver-leistung-dialog");
  await expect(dialog, errors.join("\n")).toBeVisible();
  await expect(pickerValueInput(dialog, /Дата оказания/)).toHaveValue("15.01.2026");
  const field = dialog.getByRole("group", { name: /Дата оказания/ });
  const save = dialog.getByTestId("deliver-leistung-confirm");

  // A day far ahead: the field shows it, says why it is not taken, and the
  // button sends nothing (before the fix it sent 2026-01-15).
  await field.getByRole("spinbutton").first().click();
  await page.keyboard.type("01012099", { delay: 80 });
  await dialog.getByText("Сопровождение консьержа").click();
  await expect(pickerValueInput(dialog, /Дата оказания/)).toHaveValue("01.01.2099");
  await expect(dialog.getByTestId("date-entry-refused")).toContainText("Дата в будущем не допускается.");
  await expect(save).toBeDisabled();
  await save.click({ force: true });
  expect(sent).toEqual([]);

  // A past day is sent exactly as shown.
  await field.getByRole("spinbutton").first().click();
  await page.keyboard.type("02022026", { delay: 80 });
  await dialog.getByText("Сопровождение консьержа").click();
  await expect(pickerValueInput(dialog, /Дата оказания/)).toHaveValue("02.02.2026");
  await expect(dialog.getByTestId("date-entry-refused")).toHaveCount(0);
  await expect(save).toBeEnabled();
  await save.click();
  await expect.poll(() => sent).toEqual([{ service_date: "2026-02-02" }]);
});
