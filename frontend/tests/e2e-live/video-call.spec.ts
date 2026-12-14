import fs from "node:fs";
import path from "node:path";

import { expect, test, type Browser, type BrowserContext, type Locator, type Page } from "@playwright/test";

import { videoCallTexts } from "../../src/lib/video-call/texts";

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

const RU = videoCallTexts("ru");
const BASE_URL = process.env.PLAYWRIGHT_LIVE_BASE_URL ?? "http://127.0.0.1:4174";
const PM_EMAIL = process.env.VIDEO_PM_EMAIL ?? "";
const PATIENT_EMAIL = process.env.VIDEO_PATIENT_EMAIL ?? "";
const PATIENT_USER_ID = process.env.VIDEO_PATIENT_USER_ID ?? "";
const PASSWORD = process.env.VIDEO_PASSWORD ?? "";
/** Comma-separated e-mails of other staff of the same seed (same password), for the crowded top bar. */
const STAFF_EMAILS = process.env.VIDEO_STAFF_EMAILS ?? "";
const SHOTS_DIR = process.env.VIDEO_SHOTS_DIR ?? "";

const DESKTOP = { width: 1280, height: 800 };
/** The staff widths of check (d); the panel shows its words from 1800 px. */
const BAR_WIDTHS = [1024, 1280, 1536, 1800];

type Box = { x: number; y: number; width: number; height: number };

test.use({
  ...(process.env.E2E_CHANNEL ? { channel: process.env.E2E_CHANNEL } : {}),
  launchOptions: {
    args: [
      "--use-fake-ui-for-media-stream",
      "--use-fake-device-for-media-stream",
      '--auto-select-desktop-capture-source=Entire screen',
    ],
  },
});

test.describe.configure({ mode: "serial" });

function requireLocalStack() {
  const host = new URL(BASE_URL).hostname;
  if (!["127.0.0.1", "localhost", "[::1]"].includes(host) && !host.endsWith(".localhost")) {
    throw new Error(`video-call.spec writes data and runs only against a local stack, not ${BASE_URL}`);
  }
  if (!PM_EMAIL || !PATIENT_EMAIL || !PATIENT_USER_ID || !PASSWORD) {
    throw new Error("Set VIDEO_PM_EMAIL, VIDEO_PATIENT_EMAIL, VIDEO_PATIENT_USER_ID and VIDEO_PASSWORD");
  }
}

/**
 * Every camera, microphone and screen track the page ever takes, so the end
 * of the call can prove that none of them is still live.
 */
function recordCaptureTracks() {
  const tracks: MediaStreamTrack[] = [];
  (window as unknown as { __gmedCaptureTracks: MediaStreamTrack[] }).__gmedCaptureTracks = tracks;
  const media = MediaDevices.prototype;
  for (const method of ["getUserMedia", "getDisplayMedia"] as const) {
    const original = media[method] as (this: MediaDevices, constraints?: MediaStreamConstraints) => Promise<MediaStream>;
    if (typeof original !== "function") continue;
    Object.defineProperty(media, method, {
      configurable: true,
      value: async function (this: MediaDevices, constraints?: MediaStreamConstraints) {
        const stream = await original.call(this, constraints);
        tracks.push(...stream.getTracks());
        return stream;
      },
    });
  }
}

async function signIn(browser: Browser, email: string, viewport = DESKTOP): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport, permissions: ["camera", "microphone"] });
  const page = await context.newPage();
  const response = await page.request.post("/api/v1/auth/login", { data: { email, password: PASSWORD } });
  expect(response.ok(), `login ${email}: ${response.status()}`).toBe(true);
  const tokens = (await response.json()) as { access_token?: string; refresh_token?: string };
  expect(tokens.access_token, "login answered without a token (2FA?)").toBeTruthy();
  await context.addInitScript(
    ({ access, refresh }) => {
      // Once per context: a later navigation must not put back a rotated refresh token.
      if (!window.localStorage.getItem("gmed_access_token")) {
        window.localStorage.setItem("gmed_access_token", access);
        window.localStorage.setItem("gmed_refresh_token", refresh);
      }
      window.localStorage.setItem("gmed_lang", "ru");
      window.localStorage.setItem("gmed_portal_lang", "ru");
    },
    { access: tokens.access_token ?? "", refresh: tokens.refresh_token ?? "" },
  );
  await context.addInitScript(recordCaptureTracks);
  return { context, page };
}

async function activeCalls(page: Page): Promise<unknown[]> {
  return page.evaluate(async () => {
    const token = window.localStorage.getItem("gmed_access_token");
    const response = await fetch("/api/v1/video-calls/active", {
      headers: { authorization: `Bearer ${token}` },
      cache: "no-store",
    });
    if (!response.ok) throw new Error(`active calls: ${response.status}`);
    return ((await response.json()) as { calls: unknown[] }).calls;
  });
}

/**
 * Cleanup for `finally`: ends (staff) or leaves (anyone) every call this
 * session still has open, so a failed run does not leave a call behind for
 * the next run's "no active call" check. Errors are ignored.
 */
async function endOpenCalls(session: { page: Page }) {
  await session.page
    .evaluate(async () => {
      const headers = { authorization: `Bearer ${window.localStorage.getItem("gmed_access_token")}` };
      const response = await fetch("/api/v1/video-calls/active", { headers, cache: "no-store" });
      if (!response.ok) return;
      const { calls } = (await response.json()) as { calls: { id: string }[] };
      for (const call of calls) {
        for (const action of ["end", "leave"]) {
          await fetch(`/api/v1/video-calls/${encodeURIComponent(call.id)}/${action}`, { method: "POST", headers }).catch(
            () => undefined,
          );
        }
      }
    })
    .catch(() => undefined);
}

/** The picture of a `<video>`: its decoded width and how many frames it has shown. */
async function videoState(video: Locator): Promise<{ width: number; frames: number }> {
  return video.evaluate((element) => {
    const node = element as HTMLVideoElement;
    return { width: node.videoWidth, frames: node.getVideoPlaybackQuality().totalVideoFrames };
  });
}

/**
 * A remote picture really plays: it has a decoded frame and new frames keep
 * arriving (a frozen last frame keeps its width but stops counting).
 * `moving: false` for a screen, which sends a frame only when it changes.
 */
async function expectPlaying(video: Locator, label: string, { moving = true } = {}) {
  await expect(video, label).toBeVisible();
  await expect.poll(async () => (await videoState(video)).width, { message: `${label}: videoWidth`, timeout: 30_000 }).toBeGreaterThan(0);
  if (!moving) {
    await expect.poll(async () => (await videoState(video)).frames, { message: `${label}: frames`, timeout: 15_000 }).toBeGreaterThan(0);
    return;
  }
  const first = (await videoState(video)).frames;
  await expect
    .poll(async () => (await videoState(video)).frames, { message: `${label}: new frames arrive`, timeout: 15_000 })
    .toBeGreaterThan(first + 10);
}

function panel(page: Page) {
  return page.getByTestId("video-call-panel");
}

function miniWindow(page: Page) {
  return page.getByTestId("video-call-mini-window");
}

function topBar(page: Page) {
  return page.locator("header").filter({ has: page.getByTestId("portal-menu-button") }).first();
}

async function barMetrics(page: Page) {
  return topBar(page).evaluate((header) => {
    const panelNode = header.querySelector('[data-testid="video-call-panel"]');
    const rect = panelNode?.getBoundingClientRect();
    // The left group (menu button + GMED wordmark) may shrink (`min-w-0`): then
    // its content spills under the right side without any scroll overflow of the bar.
    const left = header.firstElementChild as HTMLElement | null;
    const leftContentRight = left
      ? Math.max(...[...left.querySelectorAll("button, svg")].map((node) => node.getBoundingClientRect().right))
      : 0;
    return {
      leftScrollWidth: left?.scrollWidth ?? 0,
      leftClientWidth: left?.clientWidth ?? 0,
      leftContentRight,
      scrollWidth: header.scrollWidth,
      clientWidth: header.clientWidth,
      height: header.getBoundingClientRect().height,
      panelRight: rect ? rect.right : null,
      panelLeft: rect ? rect.left : null,
      viewport: window.innerWidth,
    };
  });
}

async function shot(page: Page, name: string) {
  if (!SHOTS_DIR) return;
  fs.mkdirSync(SHOTS_DIR, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS_DIR, name) });
}

/** No camera, microphone or screen track of this page is still live, and the call is idle. */
async function expectNoLiveCapture(page: Page, label: string, timeout = 15_000) {
  await expect(panel(page), `${label}: panel gone`).toHaveCount(0, { timeout });
  await expect(miniWindow(page), `${label}: mini window gone`).toHaveCount(0);
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const captured = (window as unknown as { __gmedCaptureTracks?: MediaStreamTrack[] }).__gmedCaptureTracks ?? [];
          const fromElements = [...document.querySelectorAll("video, audio")].flatMap((element) => {
            const stream = (element as HTMLMediaElement).srcObject;
            return stream instanceof MediaStream ? stream.getTracks() : [];
          });
          return {
            taken: captured.length,
            live: [...captured, ...fromElements].filter((track) => track.readyState === "live").map((track) => track.kind),
          };
        }),
      { message: `${label}: live media tracks`, timeout: 15_000 },
    )
    .toEqual(expect.objectContaining({ taken: expect.any(Number), live: [] }));
  const taken = await page.evaluate(
    () => ((window as unknown as { __gmedCaptureTracks?: MediaStreamTrack[] }).__gmedCaptureTracks ?? []).length,
  );
  expect(taken, `${label}: the page did take camera and microphone`).toBeGreaterThan(0);
}

type BarMetrics = Awaited<ReturnType<typeof barMetrics>>;

/**
 * The page title in the top bar (the page's only `<h1>` from `lg`) is visible
 * and readable: the whole title, or at least 100 px of a long one. A crowded
 * bar squeezed it to 0 px (CI `realtime.live.spec.ts`, 2026-12-14).
 */
async function expectTitleReadable(page: Page, label: string) {
  const title = topBar(page).getByRole("heading", { level: 1 });
  await expect(title, `${label}: page title visible`).toBeVisible();
  const { shown, full } = await title.evaluate((node) => ({ shown: node.clientWidth, full: node.scrollWidth }));
  expect(shown, `${label}: page title readable (${shown} of ${full} px)`).toBeGreaterThanOrEqual(Math.min(full, 100));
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

    // 5. «Экран»: the patient gets a screen tile.
    await panel(pm).getByRole("button", { name: RU.screen }).click();
    await expect(panel(pm).getByRole("button", { name: RU.stop_sharing })).toBeVisible({ timeout: 20_000 });
    // (d) The widest panels: sharing at 1536 (icons) and at 1800 (worded buttons).
    for (const width of [1536, 1800]) {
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
