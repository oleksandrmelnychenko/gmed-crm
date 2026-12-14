import fs from "node:fs";
import path from "node:path";

import { expect, type Browser, type BrowserContext, type Locator, type Page } from "@playwright/test";

import { videoCallStaffTexts, videoCallTexts } from "../../../src/lib/video-call/texts";

/**
 * Shared pieces of the live video-call specs (`video-call.spec.ts`,
 * `video-conference.spec.ts`). They run only against a local stack: they
 * write data.
 */

export const RU = videoCallTexts("ru");
export const RU_STAFF = videoCallStaffTexts("ru");
export const BASE_URL = process.env.PLAYWRIGHT_LIVE_BASE_URL ?? "http://127.0.0.1:4174";
export const PASSWORD = process.env.VIDEO_PASSWORD ?? "";
export const SHOTS_DIR = process.env.VIDEO_SHOTS_DIR ?? "";

export const DESKTOP = { width: 1280, height: 800 };

/** Chromium with a fake camera, microphone and screen, for `test.use`. */
export const FAKE_MEDIA = {
  ...(process.env.E2E_CHANNEL ? { channel: process.env.E2E_CHANNEL } : {}),
  launchOptions: {
    args: [
      "--use-fake-ui-for-media-stream",
      "--use-fake-device-for-media-stream",
      "--auto-select-desktop-capture-source=Entire screen",
    ],
  },
};

export type Session = { context: BrowserContext; page: Page };

/** Refuses anything but a local stack. */
export function requireLocalHost(spec: string) {
  const host = new URL(BASE_URL).hostname;
  if (!["127.0.0.1", "localhost", "[::1]"].includes(host) && !host.endsWith(".localhost")) {
    throw new Error(`${spec} writes data and runs only against a local stack, not ${BASE_URL}`);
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

export async function signIn(browser: Browser, email: string, viewport = DESKTOP): Promise<Session> {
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

/** A GET of the API with the page's own token. */
export async function apiGet<T>(page: Page, url: string): Promise<T> {
  return page.evaluate(async (target) => {
    const token = window.localStorage.getItem("gmed_access_token");
    const response = await fetch(target, { headers: { authorization: `Bearer ${token}` }, cache: "no-store" });
    if (!response.ok) throw new Error(`${target}: ${response.status}`);
    return response.json();
  }, url) as Promise<T>;
}

export async function activeCalls(page: Page): Promise<unknown[]> {
  return (await apiGet<{ calls: unknown[] }>(page, "/api/v1/video-calls/active")).calls;
}

/**
 * Cleanup for `finally`: ends (staff) or leaves (anyone) every call this
 * session still has open, so a failed run does not leave a call behind for
 * the next run's "no active call" check. Errors are ignored.
 */
export async function endOpenCalls(session: { page: Page }) {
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
export async function expectPlaying(video: Locator, label: string, { moving = true } = {}) {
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

export function panel(page: Page) {
  return page.getByTestId("video-call-panel");
}

export function miniWindow(page: Page) {
  return page.getByTestId("video-call-mini-window");
}

export function overlay(page: Page) {
  return page.getByTestId("video-call-overlay");
}

export function topBar(page: Page) {
  return page.locator("header").filter({ has: page.getByTestId("portal-menu-button") }).first();
}

export async function barMetrics(page: Page) {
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

export type BarMetrics = Awaited<ReturnType<typeof barMetrics>>;

export async function shot(page: Page, name: string) {
  if (!SHOTS_DIR) return;
  fs.mkdirSync(SHOTS_DIR, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS_DIR, name) });
}

/** No camera, microphone or screen track of this page is still live, and the call is idle. */
export async function expectNoLiveCapture(page: Page, label: string, timeout = 15_000) {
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

/**
 * The page title in the top bar (the page's only `<h1>` from `lg`) is visible
 * and readable: the whole title, or at least 100 px of a long one. A crowded
 * bar squeezed it to 0 px (CI `realtime.live.spec.ts`, 2026-12-14).
 */
export async function expectTitleReadable(page: Page, label: string) {
  const title = topBar(page).getByRole("heading", { level: 1 });
  await expect(title, `${label}: page title visible`).toBeVisible();
  const { shown, full } = await title.evaluate((node) => ({ shown: node.clientWidth, full: node.scrollWidth }));
  expect(shown, `${label}: page title readable (${shown} of ${full} px)`).toBeGreaterThanOrEqual(Math.min(full, 100));
}
