import { expect, test, type Page, type Request } from "@playwright/test";

import {
  DESKTOP,
  FAKE_MEDIA,
  PASSWORD,
  RU,
  RU_STAFF,
  activeCalls,
  barMetrics,
  endOpenCalls,
  expectNoLiveCapture,
  expectPlaying,
  expectTitleReadable,
  miniWindow,
  panel,
  requireLocalHost,
  shot,
  signIn,
  topBar,
  type BarMetrics,
} from "./support/video-call-helpers";

/**
 * One real call between two browsers against a real LiveKit server: a patient
 * manager starts it from the chat, that manager's assigned patient answers in
 * the portal. Runs only against a local stack (it writes data):
 *
 *   PLAYWRIGHT_LIVE_SKIP_SETUP=1 PLAYWRIGHT_LIVE_BASE_URL=http://127.0.0.1:4191 \
 *   VIDEO_PM_EMAIL=… VIDEO_PATIENT_EMAIL=… VIDEO_PATIENT_USER_ID=… VIDEO_PASSWORD=… \
 *   [VIDEO_STAFF_EMAILS=…] \
 *   E2E_CHANNEL=chrome npx playwright test -c playwright.live.config.ts video-call
 *
 * `VIDEO_SHOTS_DIR` (optional) receives the screenshots for the product owner.
 */

const PM_EMAIL = process.env.VIDEO_PM_EMAIL ?? "";
const PATIENT_EMAIL = process.env.VIDEO_PATIENT_EMAIL ?? "";
const PATIENT_USER_ID = process.env.VIDEO_PATIENT_USER_ID ?? "";
/** Comma-separated e-mails of other staff of the same seed (same password), for the crowded top bar. */
const STAFF_EMAILS = process.env.VIDEO_STAFF_EMAILS ?? "";

/** The staff widths of check (d); the panel shows its words from 1920 px. */
const BAR_WIDTHS = [1024, 1280, 1536, 1920];

type Box = { x: number; y: number; width: number; height: number };

test.use(FAKE_MEDIA);

test.describe.configure({ mode: "serial" });

function requireLocalStack() {
  requireLocalHost("video-call.spec");
  if (!PM_EMAIL || !PATIENT_EMAIL || !PATIENT_USER_ID || !PASSWORD) {
    throw new Error("Set VIDEO_PM_EMAIL, VIDEO_PATIENT_EMAIL, VIDEO_PATIENT_USER_ID and VIDEO_PASSWORD");
  }
}

/**
 * The bar and panel at one width during the call, against the same bar idle:
 * no overflow, the left group (menu button + logo) squeezed no more than idle
 * and clear of the panel, the idle height, the panel inside the window; from
 * 1280 px the page title stays readable.
 */
async function expectBarFits(
  page: Page,
  width: number,
  idle: BarMetrics | undefined,
  label: string,
  { leftGroup = true }: { leftGroup?: boolean } = {},
) {
  await page.setViewportSize({ width, height: DESKTOP.height });
  await expect(panel(page)).toBeVisible();
  const metrics = await barMetrics(page);
  await shot(page, `bar-${label.replace(/\W+/g, "-")}-${width}.png`);
  const idleSqueeze = idle ? Math.max(0, idle.leftScrollWidth - idle.leftClientWidth) : 0;
  expect(metrics.scrollWidth, `${label} at ${width}: no overflow`).toBeLessThanOrEqual(metrics.clientWidth + 1);
  if (leftGroup) {
    expect(metrics.leftScrollWidth - metrics.leftClientWidth, `${label} at ${width}: menu button and logo squeezed no more than idle`).toBeLessThanOrEqual(idleSqueeze + 1);
    expect(metrics.leftContentRight, `${label} at ${width}: menu button and logo left of the panel`).toBeLessThanOrEqual(metrics.panelLeft ?? Infinity);
  }
  expect(metrics.height, `${label} at ${width}: same height as idle`).toBe(idle?.height);
  expect(metrics.panelLeft ?? -1, `${label} at ${width}: panel inside the window`).toBeGreaterThanOrEqual(0);
  expect(metrics.panelRight ?? Infinity, `${label} at ${width}: panel inside the window`).toBeLessThanOrEqual(metrics.viewport);
  // Only the staff bar carries the page title; the patient is measured at 360 px.
  if (width >= 1280) await expectTitleReadable(page, `${label} at ${width}`);
}

/**
 * The manager calls from the chat, the patient answers the incoming card, and
 * each side plays the other's camera.
 */
async function connectCall(pm: Page, pt: Page) {
  // 1. The manager starts the call from the conversation with the patient.
  await pm.goto(`/chat?peer=${encodeURIComponent(PATIENT_USER_ID)}`);
  const callButton = pm.getByRole("main").getByRole("button", { name: RU.call, exact: true });
  await expect(callButton).toBeEnabled();
  await callButton.click();
  const managerPrejoin = pm.getByTestId("video-call-prejoin");
  await expect(managerPrejoin).toBeVisible();
  await managerPrejoin.getByRole("button", { name: RU.enter }).click();
  await expect(panel(pm)).toBeVisible({ timeout: 30_000 });
  await expect(panel(pm).getByText(RU.calling)).toBeVisible();
  await expect(callButton).toBeDisabled();

  // 2. The patient answers the incoming card.
  const incoming = pt.getByTestId("incoming-video-call");
  await expect(incoming).toBeVisible({ timeout: 30_000 });
  await expect(incoming.getByRole("button", { name: RU.answer })).toBeVisible();
  await shot(pt, "3-patient-incoming-call.png");
  await incoming.getByRole("button", { name: RU.answer }).click();
  const patientPrejoin = pt.getByTestId("video-call-prejoin");
  await expect(patientPrejoin).toBeVisible();
  await patientPrejoin.getByRole("button", { name: RU.enter }).click();

  // 3. Each side plays the other's camera.
  await expect(miniWindow(pt)).toBeVisible({ timeout: 30_000 });
  await expect(miniWindow(pm)).toBeVisible({ timeout: 30_000 });
  await expect(panel(pm).getByText(RU.calling)).toHaveCount(0);
  await expectPlaying(miniWindow(pm).locator("video"), "manager sees the patient");
  await expectPlaying(miniWindow(pt).locator("video"), "patient sees the manager");
}

test("a patient manager calls the assigned patient from the chat", async ({ browser }) => {
  // The patient is closed out by the server's 60 s staff grace plus a reconcile tick.
  test.setTimeout(420_000);
  requireLocalStack();

  const manager = await signIn(browser, PM_EMAIL);
  const patient = await signIn(browser, PATIENT_EMAIL);
  const pm = manager.page;
  const pt = patient.page;
  const consoleErrors: string[] = [];
  for (const [who, page] of [["pm", pm], ["patient", pt]] as const) {
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(`${who}: ${message.text()}`);
    });
  }

  try {
    await pt.goto("/");
    await pm.goto("/patients");
    // The local backend has video on; DEV (and an unconfigured server) would say false.
    const me = await pm.evaluate(async () => {
      const token = window.localStorage.getItem("gmed_access_token");
      const response = await fetch("/api/v1/me", { headers: { authorization: `Bearer ${token}` } });
      return (await response.json()) as { video_calls_enabled?: boolean };
    });
    expect(me.video_calls_enabled, "/me on the local backend enables video").toBe(true);
    expect(await activeCalls(pm), "no call left over from an earlier run").toEqual([]);

    // The idle top bars on the pages the call is measured on.
    const idleBars = new Map<number, BarMetrics>();
    for (const width of BAR_WIDTHS) {
      await pm.setViewportSize({ width, height: DESKTOP.height });
      await expect(topBar(pm)).toBeVisible();
      const idle = await barMetrics(pm);
      expect(idle.scrollWidth, `idle manager bar at ${width}: no overflow`).toBeLessThanOrEqual(idle.clientWidth + 1);
      if (width >= 1280) await expectTitleReadable(pm, `idle manager bar at ${width}`);
      idleBars.set(width, idle);
    }
    await pm.setViewportSize(DESKTOP);
    await pt.setViewportSize({ width: 360, height: DESKTOP.height });
    await expect(topBar(pt)).toBeVisible();
    const patientIdle = await barMetrics(pt);
    expect(patientIdle.scrollWidth, "idle patient bar at 360: no overflow").toBeLessThanOrEqual(patientIdle.clientWidth + 1);
    await pt.setViewportSize(DESKTOP);

    await connectCall(pm, pt);

    // 3b. The mini window, dragged by its body, moves off the chat's send button and stays inside.
    const sendButton = pm.getByRole("main").getByRole("button", { name: "Отправить", exact: true });
    const sendBox = await sendButton.boundingBox();
    const startBox = await miniWindow(pm).boundingBox();
    expect(sendBox && startBox, "send button and mini window on screen").toBeTruthy();
    const overlaps = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
    await pm.mouse.move(startBox!.x + startBox!.width / 2, startBox!.y + startBox!.height / 2);
    await pm.mouse.down();
    await pm.mouse.move(startBox!.x - 500, startBox!.y - 300, { steps: 10 });
    await pm.mouse.up();
    await expect.poll(async () => (await miniWindow(pm).boundingBox())?.x ?? Infinity).toBeLessThan(startBox!.x - 400);
    const draggedBox = (await miniWindow(pm).boundingBox())!;
    expect(overlaps(draggedBox, sendBox!), "dragged mini window clear of the send button").toBe(false);
    expect(draggedBox.x).toBeGreaterThanOrEqual(0);
    expect(draggedBox.y).toBeGreaterThanOrEqual(0);
    // The drag pressed nothing: not expanded, still in the call.
    await expect(pm.getByTestId("video-call-overlay")).toHaveCount(0);
    await expect(panel(pm)).toBeVisible();
    // Dragged onto the page's edge it stays inside the window.
    const midBox = (await miniWindow(pm).boundingBox())!;
    await pm.mouse.move(midBox.x + midBox.width / 2, midBox.y + midBox.height / 2);
    await pm.mouse.down();
    await pm.mouse.move(-400, -400, { steps: 6 });
    await pm.mouse.up();
    const clampedBox = (await miniWindow(pm).boundingBox())!;
    expect(clampedBox.x, "clamped left").toBeGreaterThanOrEqual(0);
    expect(clampedBox.y, "clamped top").toBeGreaterThanOrEqual(0);
    // Back to a spot clear of the send button and the top bar, kept for the session.
    await pm.mouse.move(clampedBox.x + clampedBox.width / 2, clampedBox.y + clampedBox.height / 2);
    await pm.mouse.down();
    await pm.mouse.move(draggedBox.x + draggedBox.width / 2, draggedBox.y + draggedBox.height / 2, { steps: 6 });
    await pm.mouse.up();
    const placedBox = (await miniWindow(pm).boundingBox())!;
    expect(overlaps(placedBox, sendBox!), "mini window clear of the send button").toBe(false);
    const stored = await pm.evaluate(() => window.sessionStorage.getItem("gmed_video_mini_window_position"));
    expect(JSON.parse(stored ?? "null"), "position kept for the session").toEqual({
      x: Math.round(placedBox.x),
      y: Math.round(placedBox.y),
    });

    // 4. (a) The manager moves to «Пациенты» inside the app: the call goes on.
    await pm.getByRole("link", { name: /^Пациенты$/ }).first().click();
    await expect(pm).toHaveURL(/\/patients(\?|$)/);
    await expect(panel(pm)).toBeVisible();
    await expect(miniWindow(pm)).toBeVisible();
    const afterNavigation = (await miniWindow(pm).boundingBox())!;
    expect(Math.abs(afterNavigation.x - placedBox.x), "mini window keeps its place across navigation").toBeLessThanOrEqual(1);
    expect(Math.abs(afterNavigation.y - placedBox.y), "mini window keeps its place across navigation").toBeLessThanOrEqual(1);
    await expectPlaying(miniWindow(pm).locator("video"), "manager still sees the patient on /patients");
    await expectPlaying(miniWindow(pt).locator("video"), "patient still sees the manager");
    await shot(pm, "1-manager-patients-page-header-panel-and-mini-window.png");

    // A muted microphone: a distinct button in the header, in words in the mini window.
    await panel(pm).getByRole("button", { name: RU.mic, exact: true }).click();
    const mutedButton = panel(pm).getByRole("button", { name: RU.mic_off, exact: true });
    await expect(mutedButton).toHaveAttribute("data-variant", "destructive");
    await expect(miniWindow(pm).getByText(RU.mic_off, { exact: true })).toBeVisible();
    await shot(pm, "5-muted-states.png");
    await mutedButton.click();
    await expect(panel(pm).getByRole("button", { name: RU.mic, exact: true })).toHaveAttribute("data-variant", "ghost");
    await expect(miniWindow(pm).getByText(RU.mic_off, { exact: true })).toHaveCount(0);

    // Expanded view with both pictures.
    await panel(pm).getByRole("button", { name: RU.expand }).click();
    const overlay = pm.getByTestId("video-call-overlay");
    await expect(overlay).toBeVisible();
    await expect(overlay.locator("figure")).toHaveCount(2);
    await expect(overlay.locator("figure video")).toHaveCount(2);
    for (const video of await overlay.locator("figure video").all()) {
      await expectPlaying(video, "expanded tile");
    }
    await shot(pm, "2-manager-expanded-view.png");
    await overlay.getByRole("button", { name: RU.collapse }).click();
    await expect(overlay).toHaveCount(0);
    await expect(panel(pm)).toBeVisible();

    // A drop followed by an immediate rejoin can look like an uninterrupted call.
    const transitions: string[] = [];
    const observeCall = (request: Request) => {
      if (request.isNavigationRequest() || /\/video-calls\/[^/]+\/(join|leave|end)(\?|$)/.test(request.url())) {
        transitions.push(new URL(request.url()).pathname);
      }
    };
    pm.on("request", observeCall);
    try {
      const bell = pm.getByTestId("topbar-notifications");
      const video = await miniWindow(pm).locator("video").elementHandle();
      for (let i = 0; i < 3; i++) {
        await miniWindow(pm).getByRole("button", { name: RU.expand }).click();
        await overlay.getByRole("button", { name: RU.collapse }).click();
        await expect(miniWindow(pm)).toBeVisible();
        expect(await video.evaluate((node) => node.isConnected)).toBe(true);
        await bell.click();
        await expect(pm.getByRole("dialog", { name: "Уведомления" })).toBeVisible();
        await expectPlaying(miniWindow(pm).locator("video"), "patient visible with notifications open");
        await pm.keyboard.press("Escape");
        await expect(bell).toHaveAttribute("aria-expanded", "false");
        await expectPlaying(miniWindow(pt).locator("video"), "manager remains in the call");
      }
      expect(transitions).toEqual([]);
    } finally {
      pm.off("request", observeCall);
    }

    // 5. «Экран»: the patient gets a screen tile.
    await panel(pm).getByRole("button", { name: RU.screen }).click();
    await expect(panel(pm).getByRole("button", { name: RU.stop_sharing })).toBeVisible({ timeout: 20_000 });
    // (d) The widest panels: sharing at 1536 (icons) and at 1920 (worded buttons).
    for (const width of [1536, 1920]) {
      await expectBarFits(pm, width, idleBars.get(width), "manager bar while sharing");
    }
    await shot(pm, "4-manager-sharing-screen.png");
    await pm.setViewportSize(DESKTOP);
    await miniWindow(pt).getByRole("button", { name: RU.expand }).click();
    const patientOverlay = pt.getByTestId("video-call-overlay");
    await expect(patientOverlay).toBeVisible();
    const screenTile = patientOverlay.locator("figure").filter({ hasText: RU.screen });
    await expect(screenTile).toHaveCount(1, { timeout: 20_000 });
    await expectPlaying(screenTile.locator("video"), "patient sees the shared screen", { moving: false });
    await expect(screenTile).toHaveAttribute("data-tile-mode", "main");
    const presenter = patientOverlay.locator('figure[data-tile-mode="thumbnail"]').first();
    await presenter.getByRole("button").click();
    const main = patientOverlay.locator('figure[data-tile-mode="main"]');
    await expect(main).toHaveAttribute("data-tile-kind", "camera");
    await expectPlaying(main.locator("video"), "presenter's camera can be enlarged");
    await screenTile.getByRole("button").click();
    await expect(screenTile).toHaveAttribute("data-tile-mode", "main");
    await screenTile.getByRole("button").click();
    await expect(screenTile).toHaveAttribute("data-tile-mode", "solo");
    await screenTile.getByRole("button").click();
    await expect(screenTile).toHaveAttribute("data-tile-mode", "main");
    await patientOverlay.getByRole("button", { name: RU.collapse }).click();
    await expect(patientOverlay).toHaveCount(0);
    // The mini window shows the shared screen first.
    await expectPlaying(miniWindow(pt).locator("video"), "patient's mini window shows the screen", { moving: false });
    await panel(pm).getByRole("button", { name: RU.stop_sharing }).click();
    await expect(panel(pm).getByRole("button", { name: RU.screen })).toBeVisible();
    // After the share the patient sees the manager's camera again.
    await expectPlaying(miniWindow(pt).locator("video"), "patient sees the manager's camera after the share");

    // (d) The top bar neither wraps nor overflows during the call.
    for (const width of BAR_WIDTHS) {
      await expectBarFits(pm, width, idleBars.get(width), "manager bar");
    }
    await pm.setViewportSize(DESKTOP);
    // The portal's logo at 360 px is the open case of the fixme test at the end.
    await expectBarFits(pt, 360, patientIdle, "patient bar", { leftGroup: false });
    await pt.setViewportSize(DESKTOP);

    // 6. (b) With a form dialog of the app open, the mini window's «Выйти» still works.
    await pm.getByRole("button", { name: /Новый пациент/ }).first().click();
    const formDialog = pm.getByRole("dialog");
    await expect(formDialog.first()).toBeVisible();
    await miniWindow(pm).getByRole("button", { name: RU.leave }).click();

    // 7. Both are back to idle, the server lists no call, (c) no device stays open.
    await expectNoLiveCapture(pm, "manager");
    await expect(formDialog.first(), "the press did not dismiss the form dialog").toBeVisible();
    // The patient stays until the server closes the call (60 s staff grace + one reconcile tick).
    await expectNoLiveCapture(pt, "patient", 150_000);
    await expect(pt.getByText(RU.staff_left)).toBeVisible();
    await expect.poll(() => activeCalls(pm), { timeout: 30_000 }).toEqual([]);
    await expect.poll(() => activeCalls(pt), { timeout: 30_000 }).toEqual([]);
    // Nothing to return to for the manager either.
    await expect(panel(pm)).toHaveCount(0);

    expect(
      consoleErrors.filter((line) => /livekit|webrtc|RTCPeerConnection|\bICE\b/i.test(line)),
      "call errors in the console",
    ).toEqual([]);
  } finally {
    await endOpenCalls(manager);
    await endOpenCalls(patient);
    await manager.context.close();
    await patient.context.close();
  }
});

// Open: next to a full row of online colleagues the call panel squeezes the
// staff logo away at 1024/1280 px (topbar.tsx, outside the video-call files).
test.fixme("the staff top bar still fits a call when eight colleagues are online", async ({ browser }) => {
  test.setTimeout(240_000);
  requireLocalStack();
  const others = STAFF_EMAILS.split(",").filter(Boolean);
  expect(others.length, "VIDEO_STAFF_EMAILS lists the scenario's other staff").toBeGreaterThanOrEqual(8);

  const manager = await signIn(browser, PM_EMAIL);
  const patient = await signIn(browser, PATIENT_EMAIL);
  try {
    // Each sign-in is a fresh session: the manager's bar shows them as online.
    for (const email of others) {
      const response = await manager.page.request.post("/api/v1/auth/login", { data: { email, password: PASSWORD } });
      expect(response.ok(), `login ${email}`).toBe(true);
    }
    await patient.page.goto("/");
    // The crowded bar idle, on the page the call starts from.
    await manager.page.goto(`/chat?peer=${encodeURIComponent(PATIENT_USER_ID)}`);
    await expect
      .poll(() => topBar(manager.page).locator("[data-online-avatar]").count(), { timeout: 30_000 })
      .toBeGreaterThanOrEqual(7);
    const idleBars = new Map<number, BarMetrics>();
    for (const width of BAR_WIDTHS) {
      await manager.page.setViewportSize({ width, height: DESKTOP.height });
      idleBars.set(width, await barMetrics(manager.page));
    }
    await manager.page.setViewportSize(DESKTOP);
    await connectCall(manager.page, patient.page);
    for (const width of BAR_WIDTHS) {
      await manager.page.setViewportSize({ width, height: DESKTOP.height });
      const metrics = await barMetrics(manager.page);
      const idle = idleBars.get(width);
      const idleSqueeze = idle ? Math.max(0, idle.leftScrollWidth - idle.leftClientWidth) : 0;
      await shot(manager.page, `bar-crowded-manager-bar-${width}.png`);
      expect.soft(metrics.scrollWidth, `crowded manager bar at ${width}: no overflow`).toBeLessThanOrEqual(metrics.clientWidth + 1);
      expect
        .soft(metrics.leftScrollWidth - metrics.leftClientWidth, `crowded manager bar at ${width}: logo squeezed no more than idle`)
        .toBeLessThanOrEqual(idleSqueeze + 1);
    }
  } finally {
    await endOpenCalls(manager);
    await endOpenCalls(patient);
    await manager.context.close();
    await patient.context.close();
  }
});

// Open: at 360 px the portal top bar (bell, theme, DE/RU/EN/ES) leaves no room for
// the logo next to the call panel (portal top bar, outside the video-call files).
test.fixme("the portal top bar keeps its logo next to a call at 360 px", async ({ browser }) => {
  test.setTimeout(240_000);
  requireLocalStack();
  const manager = await signIn(browser, PM_EMAIL);
  const patient = await signIn(browser, PATIENT_EMAIL);
  try {
    await patient.page.goto("/");
    await patient.page.setViewportSize({ width: 360, height: DESKTOP.height });
    await expect(topBar(patient.page)).toBeVisible();
    const idle = await barMetrics(patient.page);
    await patient.page.setViewportSize(DESKTOP);
    await connectCall(manager.page, patient.page);
    await expectBarFits(patient.page, 360, idle, "patient bar");
  } finally {
    await endOpenCalls(manager);
    await endOpenCalls(patient);
    await manager.context.close();
    await patient.context.close();
  }
});

test("notes of a running call go into the medical record and are read later with the call", async ({ browser }) => {
  test.setTimeout(240_000);
  requireLocalStack();
  const manager = await signIn(browser, PM_EMAIL);
  const patient = await signIn(browser, PATIENT_EMAIL);
  const pm = manager.page;
  const pt = patient.page;
  const complaint = `Synthetische Beschwerde ${Date.now()}`;
  const diagnosis = `Synthetische Diagnose ${Date.now()}`;
  const byHand = `Von Hand ${Date.now()}`;

  try {
    await pt.goto("/");
    await connectCall(pm, pt);
    const [call] = (await activeCalls(pm)) as { id: string; patient_id: string }[];
    expect(call, "the running call").toBeTruthy();
    const patientId = call.patient_id;

    // The patient has no notes button.
    await expect(panel(pt).getByRole("button", { name: "Заметки", exact: true })).toHaveCount(0);

    await panel(pm).getByRole("button", { name: "Заметки", exact: true }).click();
    const notes = pm.getByRole("textbox", { name: "Заметки" });
    await expect(notes).toBeEditable();
    await notes.click();
    await pm.keyboard.type(`${complaint}\n${diagnosis}`);
    await expect(notes).toHaveValue(`${complaint}\n${diagnosis}`);

    const record = pm.getByRole("group", { name: RU_STAFF.record_to });
    await expect(record.getByRole("button", { name: "Жалобы" })).toBeDisabled();
    await pm.keyboard.press("Shift+Home");
    // A slow answer does not grey out the other sections, and the pressed one is marked as done.
    const entries = /\/video-calls\/[^/]+\/clinical-entries$/;
    let answer = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    await pm.route(entries, async (route) => {
      await held;
      await route.continue();
    });
    const asked = pm.waitForRequest(entries);
    await record.getByRole("button", { name: "Диагноз" }).click();
    await asked;
    for (const button of await record.getByRole("button").all()) await expect(button).toBeEnabled();
    answer();
    await expect(pm.getByText("Добавлено в карту: Диагноз")).toBeVisible();
    await expect(record.getByRole("img", { name: "Добавлено в карту: Диагноз" })).toBeVisible();
    await expect(record.getByRole("button", { name: "Диагноз" })).toBeDisabled();
    await expect(record.getByRole("button", { name: "Жалобы" })).toBeEnabled();
    await shot(pm, "notes-added.png");
    await pm.unroute(entries);
    await notes.press("Control+Home");
    await pm.keyboard.press("Shift+End");
    await record.getByRole("button", { name: "Жалобы" }).click();
    await expect(pm.getByText("Добавлено в карту: Жалобы")).toBeVisible();
    await shot(pm, "notes-window.png");

    // The card opened next to the running call takes over what is sent from the notes, and
    // its own save (it replaces the whole list) keeps it.
    await pm.getByRole("link", { name: RU_STAFF.patient_card }).click();
    await expect(pm.getByText(complaint).first()).toBeVisible({ timeout: 30_000 });
    await pm.getByRole("textbox", { name: "Заметки" }).press("Control+End");
    await pm.keyboard.press("Shift+Home");
    await record.getByRole("button", { name: RU_STAFF.record_complaints }).click();
    const listed = async () =>
      pm.evaluate(async (id) => {
        const token = window.localStorage.getItem("gmed_access_token");
        const response = await fetch(`/api/v1/patients/${id}/symptoms`, { headers: { authorization: `Bearer ${token}` } });
        return JSON.stringify(await response.json());
      }, patientId);
    // Once as the diagnosis, once as the complaint that has just arrived.
    await expect(pm.getByRole("main").getByText(diagnosis, { exact: true })).toHaveCount(2, { timeout: 15_000 });
    await pm.getByRole("button", { name: "Добавить", exact: true }).nth(2).click();
    const editor = pm.getByRole("dialog", { name: /симптом/i });
    await editor.getByRole("textbox").first().fill(byHand);
    // The notes are usable while a dialog of the app is open, and do not close it.
    await notes.press("Control+End");
    await pm.keyboard.type(" offen");
    await expect(notes).toHaveValue(`${complaint}\n${diagnosis} offen`);
    await expect(editor.getByRole("textbox").first()).toHaveValue(byHand);
    await editor.getByRole("button", { name: /Сохранить|Добавить|Создать/ }).last().click();
    await expect(editor).toHaveCount(0);
    for (const text of [complaint, diagnosis, byHand]) await expect.poll(listed).toContain(text);
    await shot(pm, "notes-card-live.png");

    // The same notes inside the expanded call, still typed into.
    await miniWindow(pm).getByRole("button", { name: RU.expand }).click();
    const overlay = pm.getByTestId("video-call-overlay");
    await expect(overlay).toBeVisible();
    const inCall = overlay.getByRole("textbox", { name: "Заметки" });
    await expect(inCall).toBeEditable();
    await inCall.press("Control+End");
    await pm.keyboard.type(" weiter");
    await expect(inCall).toHaveValue(`${complaint}\n${diagnosis} offen weiter`);
    await shot(pm, "notes-expanded.png");
    await pm.setViewportSize({ width: 390, height: 780 });
    await expect(inCall).toBeVisible();
    await shot(pm, "notes-expanded-phone.png");
    await pm.setViewportSize(DESKTOP);

    // Hanging up right after typing keeps the last words.
    await inCall.press("Control+End");
    await pm.keyboard.type(" Ende");
    await overlay.getByRole("button", { name: RU.leave, exact: true }).click();
    await expect(panel(pm)).toHaveCount(0, { timeout: 30_000 });

    const details = await pm.evaluate(async (id) => {
      const token = window.localStorage.getItem("gmed_access_token");
      const response = await fetch(`/api/v1/video-calls/${id}/details`, { headers: { authorization: `Bearer ${token}` } });
      return (await response.json()) as {
        patient_id: string;
        notes: string | null;
        clinical_entries: { target: string; text: string }[];
      };
    }, call.id);
    expect(details.clinical_entries.map(({ target, text }) => ({ target, text }))).toEqual([
      { target: "diagnosis", text: diagnosis },
      { target: "complaints", text: complaint },
      { target: "complaints", text: diagnosis },
    ]);
    await expect
      .poll(async () =>
        pm.evaluate(async (id) => {
          const token = window.localStorage.getItem("gmed_access_token");
          const response = await fetch(`/api/v1/video-calls/${id}/details`, { headers: { authorization: `Bearer ${token}` } });
          return ((await response.json()) as { notes: string | null }).notes;
        }, call.id), { timeout: 15_000, intervals: [5_000] })
      .toBe(`${complaint}\n${diagnosis} offen weiter Ende`);

    await pm.goto(`/patients/${details.patient_id}?tab=clinical`);
    await expect(pm.getByText(complaint).first()).toBeVisible({ timeout: 30_000 });
    await expect(pm.getByText(diagnosis).first()).toBeVisible();
    await shot(pm, "notes-patient-card.png");

    await pm.goto("/video-calls");
    // Anywhere in the row, not only on the name.
    const row = pm.getByRole("listitem").filter({ has: pm.getByRole("button", { name: RU_STAFF.open_details }) }).first();
    await shot(pm, "calls-list.png");
    await row.click({ position: { x: 400, y: 10 } });
    const history = pm.getByRole("dialog");
    await expect(history.getByRole("heading", { name: RU_STAFF.record_entries })).toBeVisible();
    await expect(history.getByText(complaint, { exact: true })).toBeVisible();
    await expect(history.getByText(diagnosis, { exact: true }).first()).toBeVisible();
    await history.getByRole("heading", { name: RU_STAFF.record_entries }).scrollIntoViewIfNeeded();
    await shot(pm, "notes-history.png");
    // Long notes are read in a field that grows with them (not saved here).
    const text = history.getByRole("textbox", { name: RU_STAFF.call_notes });
    const height = () => text.evaluate((element) => element.clientHeight);
    const short = await height();
    await text.fill(Array.from({ length: 40 }, (_, line) => `Synthetische Zeile ${line + 1}`).join("\n"));
    expect(await height()).toBeGreaterThan(short + 100);
    await shot(pm, "notes-history-long.png");
  } finally {
    await endOpenCalls(manager);
    await endOpenCalls(patient);
    await manager.context.close();
    await patient.context.close();
  }
});
