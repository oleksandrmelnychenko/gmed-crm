import { expect, test, type Page, type Route } from "@playwright/test";
import { coldStartTestTimeout, lazyPageLoad } from "./lazy-pages";
import { chooseComboboxOption } from "./helpers";

function json(route: Route, body: unknown, status = 200) {
  return route.fulfill({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
  });
}

// The browser clock starts at 28.09.2026 12:00 in Berlin, so "today" never
// depends on the real date or on the zone of the machine running the test.
const clockNow = new Date("2026-09-28T10:00:00Z");
const berlinToday = "2026-09-28";

function berlinDate(offsetDays: number) {
  const value = new Date(`${berlinToday}T12:00:00Z`);
  value.setUTCDate(value.getUTCDate() + offsetDays);
  return value.toISOString().slice(0, 10);
}

const patientId = "b0000000-0000-0000-0000-000000000031";
const providerId = "c0000000-0000-0000-0000-000000000031";
const ownerId = "a0000000-0000-0000-0000-000000000031";
const appointmentId = "11000000-0000-0000-0000-000000000031";
const completedStatusButton = /^Abgeschlossen$/;
const completeAndScheduleButton = /Abschließen & planen/;
const dateHint = "Abschließen ist erst ab dem Termindatum möglich.";

const interpreterId = "a0000000-0000-0000-0000-000000000032";
const reportDateHint =
  "Dolmetscherberichte können erst ab dem Termindatum eingereicht und freigegeben werden.";

const pendingReport = {
  id: "report-0031",
  interpreter_id: interpreterId,
  interpreter_name: "Marina Sokolova",
  hours: "2.5",
  report_text: "Interpreted the consultation.",
  approval_status: "pending",
  notes: null,
  approved_by_name: null,
  approved_at: null,
  created_at: "2026-09-20T12:00:00Z",
  billing_leistung_id: null,
  billing_sync_status: null,
  billing_service_key: null,
};

async function openMockedAppointment(
  page: Page,
  date: string,
  options: { report?: typeof pendingReport; detailTab?: string; asInterpreter?: boolean } = {},
) {
  const statusPosts: unknown[] = [];
  const reportPosts: string[] = [];
  const listItem = {
    id: appointmentId,
    title: "Cardiology consultation",
    date,
    time_start: "10:00",
    time_end: "11:00",
    type: "medical",
    care_path_kind: "regular",
    status: "confirmed",
    location: "Berlin",
    interpreter_response: null,
    checklist_phase: "preparation",
    patient_id: patientId,
    patient_name: "Synthetic Patient",
    patient_pid: "P-0031",
    provider_id: providerId,
    provider_name: "Synthetic Clinic",
    doctor_id: null,
    doctor_name: null,
    owner_user_id: ownerId,
    owner_name: "Sarah Kovacs",
    owner_role: "patient_manager",
    interpreter_id: options.report || options.asInterpreter ? interpreterId : null,
    interpreter_name: options.report || options.asInterpreter ? "Marina Sokolova" : null,
    recurrence_series_id: null,
    recurrence_frequency: null,
    recurrence_interval: null,
    recurrence_count: null,
    recurrence_until: null,
    recurrence_index: 0,
    recurrence_series_size: 1,
    is_blocked: false,
  };
  const detail = {
    ...listItem,
    category: "consultation",
    notes: null,
    order_id: null,
    recurrence_parent_series_id: null,
    recurrence_split_from_appointment_id: null,
    recurrence_split_from_index: null,
    recurring_scope_preview: [],
    recurring_lineage_history: [],
    created_at: "2026-09-01T10:00:00Z",
  };

  await page.clock.install({ time: clockNow });
  await page.addInitScript(() => {
    window.localStorage.setItem("gmed_lang", "de");
  });
  await page.route("**/api/v1/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.replace("/api/v1", "");
    const method = route.request().method();

    if (path === "/auth/login" && method === "POST") {
      return json(route, {
        access_token: "playwright-access-token",
        refresh_token: "playwright-refresh-token",
        token_type: "Bearer",
        expires_in: 900,
      });
    }
    if (path === "/auth/logout") return json(route, { ok: true });
    if (path === "/me") {
      return json(route, {
        id: options.asInterpreter ? interpreterId : ownerId,
        email: "admin@gmed.de",
        name: "Admin GMED",
        role: options.asInterpreter ? "interpreter" : "ceo",
        created_at: "2026-01-01T00:00:00Z",
      });
    }
    if (path === `/appointments/${appointmentId}/status` && method === "POST") {
      statusPosts.push(route.request().postDataJSON());
      return json(route, { ok: true });
    }
    if (path === `/appointments/${appointmentId}`) return json(route, detail);
    if (path === "/appointments" || path.startsWith("/appointments?")) {
      return json(route, [listItem]);
    }
    if (path.startsWith("/appointments/meta/conflicts")) {
      return json(route, {
        patient_conflict_count: 0,
        interpreter_conflict_count: 0,
        has_conflicts: false,
        patient_conflicts: [],
        interpreter_conflicts: [],
      });
    }
    if (path === "/appointments/meta/staff") {
      return json(route, [{ id: ownerId, name: "Sarah Kovacs", role: "patient_manager" }]);
    }
    if (
      method === "POST" &&
      (path === `/appointments/${appointmentId}/report/approve` ||
        path === `/appointments/${appointmentId}/report/reject`)
    ) {
      reportPosts.push(path.split("/").pop() ?? "");
      return json(route, { ok: true, report_id: pendingReport.id });
    }
    if (path === `/appointments/${appointmentId}/report`) {
      return json(route, options.report ?? null);
    }
    if (path === "/patients") {
      return json(route, [
        { id: patientId, patient_id: "P-0031", first_name: "Synthetic", last_name: "Patient" },
      ]);
    }
    if (path === "/providers/taxonomy") return json(route, { nodes: [], leaves: [] });
    if (path === "/providers") {
      return json(route, [
        { id: providerId, name: "Synthetic Clinic", provider_type: "medical" },
      ]);
    }
    if (
      path.startsWith("/appointments/meta/") ||
      path.startsWith(`/appointments/${appointmentId}/`) ||
      path.startsWith("/tasks") ||
      path.startsWith("/concierge-services") ||
      path.startsWith(`/patients/${patientId}/`) ||
      path.startsWith(`/providers/${providerId}/`)
    ) {
      return json(route, []);
    }
    return json(route, { message: "Not mocked" }, 404);
  });

  await page.goto("/login");
  await page.locator("#email").fill("admin@gmed.de");
  await page.locator("#password").fill("admin123");
  await page.getByRole("button", { name: /Anmelden|Войти/i }).click();
  await page.waitForURL(/\/$/, { timeout: 15_000 });
  await page.goto(
    `/appointments?appointment=${appointmentId}&detailTab=${options.detailTab ?? "workflow"}`,
  );
  return { statusPosts, reportPosts };
}

async function expectWorkflowReady(page: Page) {
  await expect(
    page.getByRole("button", { name: completeAndScheduleButton }).first(),
  ).toBeVisible(lazyPageLoad);
  await expect(page.getByTestId("appointment-status-select").first()).toBeVisible();
}

async function openReportReview(page: Page) {
  await page.getByRole("button", { name: /Review öffnen/ }).click();
  const sheet = page.getByRole("dialog").last();
  await expect(sheet).toBeVisible();
  return sheet;
}

// QA C2-10: on a phone the appointment sheet scrolled sideways (section
// toolbars with the curator picker and the 1 week / 1 month / 6 months chips,
// timeline rows pushing their date out).
test("the appointment sheet fits a 375 px phone without sideways scrolling", async ({ page }, testInfo) => {
  test.setTimeout(coldStartTestTimeout);
  await page.setViewportSize({ width: 375, height: 812 });
  await openMockedAppointment(page, berlinDate(0), { detailTab: "workflow" });
  await expect(page.getByRole("button", { name: /1 Woche/ }).first()).toBeVisible(lazyPageLoad);
  const overflow = await page.evaluate(() => {
    const width = document.documentElement.clientWidth;
    const found: string[] = [];
    document.querySelectorAll<HTMLElement>("[role=dialog] *").forEach((element) => {
      const style = getComputedStyle(element);
      if ((style.overflowX === "auto" || style.overflowX === "scroll") && element.scrollWidth > element.clientWidth + 1) {
        found.push(`scrolls: ${(element.textContent ?? "").trim().slice(0, 40)}`);
      }
      const box = element.getBoundingClientRect();
      if (box.width > 0 && box.right > width + 1 && element.closest("[aria-hidden=true]") === null) {
        found.push(`outside: ${(element.textContent ?? "").trim().slice(0, 40)}`);
      }
    });
    return found;
  });
  await page.screenshot({ path: testInfo.outputPath("appointment-sheet-375.png") });
  expect(overflow).toEqual([]);
});

test("mobile agenda applies the selected period and keeps the patient from the URL", async ({ page }) => {
  test.setTimeout(coldStartTestTimeout);
  await page.setViewportSize({ width: 375, height: 812 });
  await openMockedAppointment(page, berlinToday);
  const patientUrl = `/appointments?patient=${patientId}`;
  await page.goto(patientUrl);

  const week = page.getByRole("button", { name: "Diese Woche", exact: true });
  const today = page.getByRole("button", { name: "Heute", exact: true });
  await expect(today).toBeVisible(lazyPageLoad);
  const visit = page.getByRole("button", { name: "Cardiology consultation", exact: true });
  await expect(visit).toBeVisible();
  await expect(page.getByText("Fehler beim Laden", { exact: true })).toHaveCount(0);
  const waitForPeriod = (end: string) => page.waitForRequest((request) => {
    const { pathname, searchParams } = new URL(request.url());
    return pathname === "/api/v1/appointments"
      && searchParams.get("patient_id") === patientId
      && searchParams.get("date_from") === berlinToday
      && searchParams.get("date_to") === end;
  });

  await Promise.all([waitForPeriod(berlinToday), today.click()]);
  await expect(today).toHaveAttribute("aria-pressed", "true");
  await Promise.all([waitForPeriod(berlinDate(6)), week.click()]);
  await expect(week).toHaveAttribute("aria-pressed", "true");
  await expect(visit).toBeVisible();
  await expect(today).toHaveAttribute("aria-pressed", "false");
  await expect(page).toHaveURL(patientUrl);

  await page.goto(`/appointments?provider=${providerId}`);
  await expect(week).toBeVisible(lazyPageLoad);
  await page.goBack();
  await expect(page).toHaveURL(patientUrl);
  await expect(today).toBeVisible(lazyPageLoad);
  await today.click();
  await expect(today).toHaveAttribute("aria-pressed", "true");
});

test.describe("appointment completion date rule", () => {
  test.describe.configure({ timeout: coldStartTestTimeout });
  test("a future appointment keeps completion closed with a hint", async ({ page }) => {
    const { statusPosts } = await openMockedAppointment(page, berlinDate(10));
    await expectWorkflowReady(page);

    // The statuses are one combobox: the closed one is a disabled option,
    // the others stay available.
    await page.getByTestId("appointment-status-select").first().click();
    await expect(page.getByRole("option", { name: completedStatusButton })).toBeDisabled();
    await expect(page.getByRole("option", { name: /^Läuft$/ })).toBeEnabled();
    await page.keyboard.press("Escape");
    await expect(
      page.getByTestId("appointment-status-completion-date-hint"),
    ).toHaveText(dateHint);
    const completeAndSchedule = page
      .getByRole("button", { name: completeAndScheduleButton })
      .first();
    await expect(completeAndSchedule).toBeDisabled();
    await expect(completeAndSchedule).toHaveAttribute("title", dateHint);
    // One hint per card: the status combobox carries it underneath.
    await expect(page.getByText(dateHint, { exact: true })).toHaveCount(1);
    expect(statusPosts).toEqual([]);
  });

  test("an appointment dated today can be completed", async ({ page }) => {
    const { statusPosts } = await openMockedAppointment(page, berlinDate(0));
    await expectWorkflowReady(page);

    await expect(
      page.getByRole("button", { name: completeAndScheduleButton }).first(),
    ).toBeEnabled();
    await expect(page.getByTestId("appointment-completion-date-hint")).toHaveCount(0);
    await expect(
      page.getByTestId("appointment-status-completion-date-hint"),
    ).toHaveCount(0);

    await chooseComboboxOption(
      page,
      page.getByTestId("appointment-status-select").first(),
      completedStatusButton,
    );
    await expect.poll(() => statusPosts).toEqual([
      { status: "completed", recurrence_scope: "single" },
    ]);
  });

  test("a pending report of a future appointment can be returned but not approved", async ({
    page,
  }) => {
    const { reportPosts } = await openMockedAppointment(page, berlinDate(10), {
      report: pendingReport,
      detailTab: "clinical",
    });
    const sheet = await openReportReview(page);

    const approve = sheet.getByRole("button", { name: /Stunden und Bericht freigeben/ });
    await expect(approve).toBeDisabled();
    await expect(approve).toHaveAttribute("title", reportDateHint);
    await expect(sheet.getByTestId("appointment-report-date-hint")).toHaveText(
      reportDateHint,
    );

    // A return needs a reason the interpreter can act on (QA 2026-11-10, D-18).
    await sheet.getByRole("button", { name: /Zur Überarbeitung zurückgeben/ }).click();
    await expect(
      sheet.getByText(/Ohne Begründung kann der Bericht nicht zur Überarbeitung/),
    ).toBeVisible();
    expect(reportPosts).toEqual([]);
    await sheet.getByTestId("report-review-note").fill("Bitte nach dem Termin einreichen");
    await sheet.getByRole("button", { name: /Zur Überarbeitung zurückgeben/ }).click();
    await expect.poll(() => reportPosts).toEqual(["reject"]);
  });

  // QA 2026-11-01, U-1: the disabled button kept the message from ever running.
  test("invalid report hours say why on save", async ({ page }) => {
    await openMockedAppointment(page, berlinDate(0), { asInterpreter: true, detailTab: "clinical" });
    await page.getByRole("button", { name: /Bericht öffnen/ }).click();
    const sheet = page.getByRole("dialog").last();
    const message = sheet.getByText("Die Stunden müssen zwischen 0,25 und 24 liegen");
    for (const hours of ["", "0", "120", "24.25"]) {
      await sheet.getByRole("spinbutton").fill(hours);
      await expect(message).toHaveCount(0);
      await sheet.locator('button[type="submit"]').click();
      await expect(message).toBeVisible();
    }
  });

  test("a pending report of today's appointment can be approved", async ({ page }) => {
    const { reportPosts } = await openMockedAppointment(page, berlinDate(0), {
      report: pendingReport,
      detailTab: "clinical",
    });
    const sheet = await openReportReview(page);

    await expect(sheet.getByTestId("appointment-report-date-hint")).toHaveCount(0);
    await sheet.getByRole("button", { name: /Stunden und Bericht freigeben/ }).click();
    await expect.poll(() => reportPosts).toEqual(["approve"]);
  });
});
