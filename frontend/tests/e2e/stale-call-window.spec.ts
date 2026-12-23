import { expect, test } from "@playwright/test";

test("a call window that cannot load leaves the page usable", async ({ page }) => {
  let documents = 0;
  page.on("request", request => { if (request.isNavigationRequest()) documents += 1; });
  await page.addInitScript(() => {
    localStorage.setItem("gmed_access_token", "stale-window-test");
    localStorage.setItem("gmed_refresh_token", "stale-window-refresh");
    localStorage.setItem("gmed_lang", "ru");
  });
  await page.routeWebSocket("**/api/**", socket => socket.close());
  const person = (user_id: string, name: string, state: string, day: string) => ({
    user_id, name, role: "concierge", is_staff: true, state, invited_by: "caller", invited_at: day,
  });
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    if (path === "/me") return route.fulfill({ json: { id: "tester", name: "Test User", email: "tester@example.test", role: "concierge", video_calls_enabled: true } });
    if (path === "/video-calls/active") {
      const day = new Date().toISOString(); // still ringing after the reload
      return route.fulfill({ json: { calls: [{
        id: "call-1", kind: "direct", state: "ringing", end_reason: null, created_at: day, staff_joined_at: day, ended_at: null,
        patient_id: null, initiator_user_id: "caller", can_end: false,
        participants: [person("caller", "Test Caller", "present", day), person("tester", "Test User", "invited", day)],
      }] } });
    }
    return route.fulfill({ json: [] });
  });
  // The tab is older than the release: the file of the window is gone.
  await page.route(/incoming-video-call\.tsx/, route => route.fulfill({ status: 404, body: "" }));

  await page.goto("/task-manager");
  await expect(page.getByTestId("call-window-error")).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "test-results/design-qa/call-window-error.png", animations: "disabled" });
  expect(documents).toBe(2); // it helped itself once, and only once
  await expect(page.getByText("Unexpected Application Error")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Задача / событие", exact: true })).toBeVisible();
});
