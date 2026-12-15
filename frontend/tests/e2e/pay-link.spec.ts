import { expect, test } from "@playwright/test";

const invoice = {
  invoice_number: "INV-TEST-42",
  amount_to_pay: "49.90",
  currency: "EUR",
  state: "payable",
};

for (const failedRefresh of [true, false]) {
  test(`a payment conflict requires a fresh invoice status before retrying (refresh fails: ${failedRefresh})`, async ({ page }) => {
    let starts = 0;
    let refreshes = 0;
    await page.route("**/public/pay/mock-payment*", async (route) => {
      if (route.request().method() === "POST") {
        starts++;
        return route.fulfill({ status: 409, json: { code: "mollie_payment_in_progress" } });
      }
      if (!starts) return route.fulfill({ json: invoice });
      refreshes++;
      if (failedRefresh && refreshes === 1) return route.fulfill({ status: 503, json: {} });
      return route.fulfill({ json: { ...invoice, state: "paid", amount_to_pay: "0.00" } });
    });
    await page.goto("/pay/mock-payment");
    const pay = page.getByTestId("pay-link-pay");
    await pay.click();
    const view = page.getByTestId("pay-link-page");
    if (failedRefresh) {
      await expect(view.getByRole("alert")).toBeVisible();
      await expect(pay).toHaveCount(0);
      await page.getByTestId("pay-link-check-status").click();
    }
    await expect(page.getByTestId("pay-link-amount")).toContainText(/0[.,]00/);
    await expect(view.getByRole("alert")).toHaveCount(0);
    await expect(pay).toHaveCount(0);
    expect(starts).toBe(1);
    expect(refreshes).toBe(failedRefresh ? 2 : 1);
  });
}

test("switching invoices while checkout starts ignores the previous payment response", async ({ page }) => {
  let releaseCheckout!: () => void;
  const checkout = new Promise<void>((resolve) => { releaseCheckout = resolve; });
  await page.route("**/public/pay/mock-first", async (route) => {
    if (route.request().method() === "GET") return route.fulfill({ json: invoice });
    await checkout;
    return route.fulfill({ json: { checkout_url: "#stale-checkout" } });
  });
  await page.route("**/public/pay/mock-next", (route) =>
    route.fulfill({ json: { ...invoice, invoice_number: "INV-TEST-43" } }));
  await page.goto("/pay/mock-first");
  const pay = page.getByTestId("pay-link-pay");
  const started = page.waitForRequest((request) => request.method() === "POST" && request.url().endsWith("/public/pay/mock-first"));
  await pay.click();
  await started;
  const response = page.waitForResponse((result) => result.request().method() === "POST" && result.url().endsWith("/public/pay/mock-first"));
  try {
    await page.evaluate(() => {
      window.history.pushState(null, "", "/pay/mock-next");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    await expect(page.getByTestId("pay-link-number")).toHaveText("INV-TEST-43");
    await expect(pay).toBeEnabled();
  } finally {
    releaseCheckout();
  }
  await (await response).finished();
  await expect(page.getByTestId("pay-link-number")).toHaveText("INV-TEST-43");
  await expect(page).toHaveURL(/\/pay\/mock-next$/);
});
