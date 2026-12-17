import { expect, test, type Locator, type Page } from "@playwright/test";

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
  overlay,
  panel,
  requireLocalHost,
  shot,
  signIn,
  type Session,
} from "./support/video-call-helpers";

/**
 * Conferences from the «Видеозвонки» menu between three (and four) browsers
 * against a real LiveKit server: ringing several people at once, a decline,
 * «Добавить участника», a refused add, a cancelled start, an ignored call
 * after the ring window, «Позвонить ещё раз», «Последние звонки» and the layout. Runs only against
 * a local stack (it writes data):
 *
 *   bash //wsl.localhost/Ubuntu-24.04/home/oleks/gmed-video-stack/run-spec.sh <output-dir> video-conference.spec.ts
 *
 * The script seeds a fresh set of synthetic users (the seed's interpreter is
 * assigned to the seed's patient) and exports VIDEO_* for them.
 * `VIDEO_SHOTS_DIR` (optional) receives the screenshots.
 */

function person(prefix: string) {
  return {
    email: process.env[`VIDEO_${prefix}_EMAIL`] ?? "",
    name: process.env[`VIDEO_${prefix}_NAME`] ?? "",
    id: process.env[`VIDEO_${prefix}_USER_ID`] ?? "",
  };
}

const PM = person("PM");
const PATIENT = person("PATIENT");
const INTERPRETER = person("INTERPRETER");
const TEAMLEAD = person("TEAMLEAD");
const BILLING = person("BILLING");

/** The server's ring window on a fresh page (`RING_START_LIMIT_MS` of the call store) plus a margin. */
const AFTER_RING_WINDOW_MS = 125_000;

test.use(FAKE_MEDIA);

test.describe.configure({ mode: "serial" });

function requireLocalStack() {
  requireLocalHost("video-conference.spec");
  for (const [label, who] of Object.entries({ PM, PATIENT, INTERPRETER, TEAMLEAD, BILLING })) {
    if (!who.email || !who.name || !who.id) throw new Error(`Set VIDEO_${label}_EMAIL, _NAME and _USER_ID (stack.sh seed)`);
  }
  if (!PASSWORD) throw new Error("Set VIDEO_PASSWORD");
}

/** «Видеозвонки» through the menu. */
async function openVideoCallsFromMenu(page: Page) {
  await page.goto("/");
  const link = page.getByRole("link", { name: /^Видеозвонки$/ }).first();
  await expect(link, "«Видеозвонки» in the menu").toBeVisible();
  await link.click();
  await expect(page).toHaveURL(/\/video-calls(\?|$)/);
  await expect(page.getByRole("heading", { name: "Видеозвонки" }).first()).toBeVisible();
}

function newCallButton(page: Page) {
  return page.getByRole("button", { name: RU_STAFF.new_call, exact: true }).first();
}

function pickerRow(dialog: Locator, name: string) {
  return dialog.getByRole("listitem").filter({ has: dialog.page().getByText(name, { exact: true }) });
}

/** Search a name in a picker and tick that row. */
async function pick(dialog: Locator, name: string) {
  await dialog.getByRole("searchbox", { name: RU_STAFF.search }).fill(name);
  const row = pickerRow(dialog, name);
  await expect(row, `${name} found by the search`).toHaveCount(1, { timeout: 10_000 });
  await row.getByRole("checkbox").check();
  await expect(row.getByRole("checkbox")).toBeChecked();
}

/** «Новый звонок» → tick → «Позвонить» → the camera check. Returns the pre-join. */
async function ringFromMenu(page: Page, names: string[]) {
  await newCallButton(page).click();
  const dialog = page.getByRole("dialog", { name: RU_STAFF.new_call });
  await expect(dialog).toBeVisible();
  for (const name of names) await pick(dialog, name);
  await dialog.getByRole("button", { name: RU_STAFF.call_people, exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const prejoin = page.getByTestId("video-call-prejoin");
  await expect(prejoin).toBeVisible();
  return prejoin;
}

async function enter(page: Page) {
  const prejoin = page.getByTestId("video-call-prejoin");
  await expect(prejoin).toBeVisible();
  await prejoin.getByRole("button", { name: RU.enter }).click();
  await expect(prejoin).toHaveCount(0, { timeout: 30_000 });
}

/** The incoming card names `caller`; «Ответить» and «Войти в звонок». */
async function answer(page: Page, caller: string) {
  const incoming = page.getByTestId("incoming-video-call");
  await expect(incoming).toBeVisible({ timeout: 30_000 });
  await expect(incoming.getByText(caller, { exact: true }), "the card names who rang").toBeVisible();
  await incoming.getByRole("button", { name: RU.answer }).click();
  await enter(page);
  await expect(miniWindow(page).or(panel(page)).first()).toBeVisible({ timeout: 30_000 });
}

async function expand(page: Page) {
  if (await overlay(page).isVisible()) return;
  const fromPanel = panel(page).getByRole("button", { name: RU.expand });
  if (await fromPanel.count()) await fromPanel.first().click();
  else await miniWindow(page).getByRole("button", { name: RU.expand }).click();
  await expect(overlay(page)).toBeVisible();
}

async function collapse(page: Page) {
  await overlay(page).getByRole("button", { name: RU.collapse }).click();
  await expect(overlay(page)).toHaveCount(0);
}

/** The expanded call shows `count` camera tiles, and each named remote picture plays. */
async function expectTiles(page: Page, who: string, count: number, remoteNames: string[]) {
  await expand(page);
  await expect(overlay(page).locator("figure"), `${who}: ${count} tiles`).toHaveCount(count, { timeout: 30_000 });
  for (const name of remoteNames) {
    const tile = overlay(page).locator("figure").filter({ has: page.locator("figcaption").getByText(name, { exact: true }) });
    await expect(tile, `${who}: one tile of ${name}`).toHaveCount(1, { timeout: 30_000 });
    await expectPlaying(tile.locator("video"), `${who} sees ${name}`);
  }
}

function recentRows(page: Page) {
  return page
    .locator('section[data-slot="record-section"]')
    .filter({ has: page.getByRole("heading", { name: RU_STAFF.recent }) })
    .first()
    .getByRole("listitem");
}

/** The newest «Последние звонки» row: the other people, the time, the direction and the length or the outcome word. */
async function expectNewestRecent(
  page: Page,
  who: string,
  { names, outgoing, outcome }: { names: string[]; outgoing: boolean; outcome: "length" | string },
) {
  await expect(page).toHaveURL(/\/video-calls/);
  const row = recentRows(page).first();
  await expect(row, `${who}: a recent call`).toBeVisible({ timeout: 20_000 });
  for (const name of names) await expect(row, `${who}: recent row names ${name}`).toContainText(name);
  await expect(row).toContainText(outgoing ? RU_STAFF.outgoing : RU_STAFF.incoming);
  await expect(row.locator(".font-mono").first(), `${who}: date and time`).toHaveText(/^\d{2}\.\d{2}\.\d{4} \d{2}:\d{2}$/);
  if (outcome === "length") {
    await expect(row.locator(".font-mono").nth(1), `${who}: call length`).toHaveText(/^\d+:\d{2}(:\d{2})?$/);
  } else {
    await expect(row, `${who}: outcome «${outcome}»`).toContainText(outcome);
  }
  await expect(row, `${who}: no running call left in the list`).not.toContainText(RU_STAFF.outcome_open);
  return row;
}

async function endForAll(page: Page) {
  await expand(page);
  await overlay(page).getByRole("button", { name: RU.end_for_all }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: RU.end_for_all, exact: true }).click();
}

async function leave(page: Page) {
  await expand(page);
  await overlay(page).getByRole("button", { name: RU.leave, exact: true }).click();
}

function watchConsole(sessions: [string, Session][]) {
  const errors: string[] = [];
  for (const [who, session] of sessions) {
    session.page.on("console", (message) => {
      if (message.type() === "error") errors.push(`${who}: ${message.text()}`);
    });
  }
  return () => errors.filter((line) => /livekit|webrtc|RTCPeerConnection|\bICE\b/i.test(line));
}

async function closeAll(sessions: Session[]) {
  for (const session of sessions) await endOpenCalls(session);
  for (const session of sessions) await session.context.close();
}

test("three colleagues in a conference from the menu: tiles, screen, layout, end for all, recent calls", async ({ browser }) => {
  test.setTimeout(420_000);
  requireLocalStack();
  const manager = await signIn(browser, PM.email);
  const interpreter = await signIn(browser, INTERPRETER.email);
  const teamlead = await signIn(browser, TEAMLEAD.email);
  const billing = await signIn(browser, BILLING.email);
  const callErrors = watchConsole([
    ["pm", manager],
    ["interpreter", interpreter],
    ["teamlead", teamlead],
  ]);
  const pm = manager.page;
  const ip = interpreter.page;
  const tl = teamlead.page;
  try {
    await ip.goto("/");
    await tl.goto("/");
    await billing.page.goto("/");
    await openVideoCallsFromMenu(pm);
    expect(await activeCalls(pm), "no call left over from an earlier run").toEqual([]);
    // (8) A hard reload stays on the page.
    await pm.reload();
    await expect(pm).toHaveURL(/\/video-calls(\?|$)/);
    await expect(pm.getByText(RU_STAFF.no_calls)).toBeVisible();
    await shot(pm, "c1-page-idle-1280.png");

    // (1) Two colleagues ticked, «Позвонить», «Войти в звонок».
    await ringFromMenu(pm, [INTERPRETER.name, TEAMLEAD.name]);
    await enter(pm);
    await expect(panel(pm)).toBeVisible({ timeout: 30_000 });
    // Each invitee's card names the caller; both answer.
    await answer(ip, PM.name);
    await answer(tl, PM.name);

    // Three tiles everywhere; every remote camera plays.
    await expectTiles(pm, "manager", 3, [INTERPRETER.name, TEAMLEAD.name]);
    await expectTiles(ip, "interpreter", 3, [PM.name, TEAMLEAD.name]);
    await expectTiles(tl, "teamlead", 3, [PM.name, INTERPRETER.name]);
    await shot(pm, "c1-expanded-three-1280.png");

    // (9) 1280 px with the call running: the page title readable, «Новый звонок» on screen (disabled in a call).
    await collapse(pm);
    await expect(pm).toHaveURL(/\/video-calls/);
    await expectTitleReadable(pm, "video-calls page in a call at 1280");
    const bar = await barMetrics(pm);
    expect(bar.scrollWidth, "top bar at 1280 in a call: no overflow").toBeLessThanOrEqual(bar.clientWidth + 1);
    const newCall = newCallButton(pm);
    await expect(newCall).toBeVisible();
    await expect(newCall, "«Новый звонок» waits while this tab is in a call").toBeDisabled();
    const newCallBox = (await newCall.boundingBox())!;
    expect(newCallBox.x + newCallBox.width, "«Новый звонок» inside the window").toBeLessThanOrEqual(DESKTOP.width);
    // «Сейчас идёт»: my call in this tab.
    const running = pm.getByRole("listitem").filter({ hasText: RU_STAFF.in_call });
    await expect(running).toHaveCount(1);
    await expect(running.getByRole("button", { name: RU.expand })).toBeVisible();
    await shot(pm, "c1-page-in-call-1280.png");

    // (1) The manager shares the screen; both colleagues see it.
    await panel(pm).getByRole("button", { name: RU.screen }).click();
    await expect(panel(pm).getByRole("button", { name: RU.stop_sharing })).toBeVisible({ timeout: 20_000 });
    for (const [who, page] of [
      ["interpreter", ip],
      ["teamlead", tl],
    ] as const) {
      await expand(page);
      const screenTile = overlay(page).locator("figure").filter({ hasText: RU.screen });
      await expect(screenTile, `${who}: a screen tile`).toHaveCount(1, { timeout: 20_000 });
      await expectPlaying(screenTile.locator("video"), `${who} sees the shared screen`, { moving: false });
    }
    await shot(ip, "c1-interpreter-sees-screen-1280.png");
    await panel(pm).getByRole("button", { name: RU.stop_sharing }).click();
    await expect(panel(pm).getByRole("button", { name: RU.screen })).toBeVisible();
    await expect(overlay(tl).locator("figure").filter({ hasText: RU.screen })).toHaveCount(0, { timeout: 20_000 });

    // (9) 375 px with three tiles.
    await tl.setViewportSize({ width: 375, height: 812 });
    await expect(overlay(tl).locator("figure")).toHaveCount(3);
    const narrow = await tl.evaluate(() => {
      const root = document.querySelector('[data-testid="video-call-overlay"]') as HTMLElement;
      const buttons = [...root.querySelectorAll("button")].map((node) => node.getBoundingClientRect());
      const tiles = [...root.querySelectorAll("figure")].map((node) => node.getBoundingClientRect());
      return {
        overflowX: root.scrollWidth - root.clientWidth,
        buttonsOutside: buttons.filter((box) => box.left < 0 || box.right > window.innerWidth + 1).length,
        tileHeights: tiles.map((box) => Math.round(box.height)),
        tileWidths: tiles.map((box) => Math.round(box.width)),
      };
    });
    await shot(tl, "c1-three-tiles-375.png");
    expect(narrow.overflowX, "375 px: no sideways overflow").toBeLessThanOrEqual(1);
    expect(narrow.buttonsOutside, "375 px: every control inside the window").toBe(0);
    for (const height of narrow.tileHeights) expect(height, "375 px: each tile has a picture area").toBeGreaterThanOrEqual(100);
    await tl.setViewportSize(DESKTOP);

    // (3) Not the caller but the interpreter adds Billing: Billing's card names the interpreter.
    await expand(ip);
    await overlay(ip).getByRole("button", { name: RU_STAFF.add_participant }).click();
    const addDialog = ip.getByRole("dialog", { name: RU_STAFF.add_participant });
    await pick(addDialog, BILLING.name);
    await addDialog.getByRole("button", { name: RU_STAFF.add, exact: true }).click();
    await expect(addDialog).toHaveCount(0);
    const billingCard = billing.page.getByTestId("incoming-video-call");
    await expect(billingCard).toBeVisible({ timeout: 30_000 });
    await expect(billingCard.getByText(INTERPRETER.name, { exact: true }), "the card names who added").toBeVisible();
    await expect(billingCard.getByText(PM.name, { exact: true })).toHaveCount(0);
    await shot(billing.page, "c1-billing-card-names-adder.png");
    await billingCard.getByRole("button", { name: RU.decline }).click();
    await expect(billingCard).toHaveCount(0);
    await expand(pm);
    await expect(overlay(pm).getByText(`${BILLING.name} · ${RU.participant_declined}`)).toBeVisible({ timeout: 20_000 });
    await expect(overlay(pm).locator("figure")).toHaveCount(3);

    // (7) «Завершить для всех»: everybody idle, nothing open on the server.
    await endForAll(pm);
    await expectNoLiveCapture(pm, "manager");
    await expectNoLiveCapture(ip, "interpreter", 30_000);
    await expectNoLiveCapture(tl, "teamlead", 30_000);
    for (const page of [pm, ip, tl]) await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);

    // «Последние звонки» for each of the three.
    await expectNewestRecent(pm, "manager", { names: [INTERPRETER.name, TEAMLEAD.name], outgoing: true, outcome: "length" });
    await shot(pm, "c1-recent-manager.png");
    for (const [who, page, others] of [
      ["interpreter", ip, [PM.name, TEAMLEAD.name]],
      ["teamlead", tl, [PM.name, INTERPRETER.name]],
    ] as const) {
      await page.goto("/video-calls");
      await expectNewestRecent(page, who, { names: [...others], outgoing: false, outcome: "length" });
    }
    expect(callErrors(), "call errors in the console").toEqual([]);
  } finally {
    await closeAll([manager, interpreter, teamlead, billing]);
  }
});

test("Billing rings two colleagues, one declines; the patient cannot be added next to Billing; the last staff member leaves", async ({
  browser,
}) => {
  test.setTimeout(420_000);
  requireLocalStack();
  const billing = await signIn(browser, BILLING.email);
  const manager = await signIn(browser, PM.email);
  const interpreter = await signIn(browser, INTERPRETER.email);
  const callErrors = watchConsole([
    ["billing", billing],
    ["pm", manager],
    ["interpreter", interpreter],
  ]);
  const bl = billing.page;
  const pm = manager.page;
  const ip = interpreter.page;
  try {
    await pm.goto("/");
    await ip.goto("/");
    // (8) Billing has no patient chat, and calls colleagues from the menu.
    await openVideoCallsFromMenu(bl);
    expect(await activeCalls(bl)).toEqual([]);
    await ringFromMenu(bl, [PM.name, INTERPRETER.name]);
    await enter(bl);
    await expect(panel(bl)).toBeVisible({ timeout: 30_000 });

    // (2) The interpreter declines; the manager answers.
    const card = ip.getByTestId("incoming-video-call");
    await expect(card).toBeVisible({ timeout: 30_000 });
    await expect(card.getByText(BILLING.name, { exact: true })).toBeVisible();
    await card.getByRole("button", { name: RU.decline }).click();
    await expect(card).toHaveCount(0);
    await answer(pm, BILLING.name);

    // The others see the decline in words; the call goes on.
    for (const [who, page, remote] of [
      ["billing", bl, PM.name],
      ["manager", pm, BILLING.name],
    ] as const) {
      await expectTiles(page, who, 2, [remote]);
      await expect(overlay(page).getByText(`${INTERPRETER.name} · ${RU.participant_declined}`), `${who}: the decline in words`).toBeVisible({
        timeout: 20_000,
      });
    }
    await shot(bl, "c2-billing-sees-decline.png");
    await expect(panel(ip)).toHaveCount(0);

    // (3) «Добавить участника» from the expanded call: Escape closes only the dialog.
    await expand(pm);
    await overlay(pm).getByRole("button", { name: RU_STAFF.add_participant }).click();
    const addDialog = pm.getByRole("dialog", { name: RU_STAFF.add_participant });
    await expect(addDialog).toBeVisible();
    await pm.keyboard.press("Escape");
    await expect(addDialog).toHaveCount(0);
    await expect(overlay(pm), "Escape in the add dialog keeps the call expanded").toBeVisible();

    // (4) The patient next to Billing: the dialog says who blocks the add.
    await overlay(pm).getByRole("button", { name: RU_STAFF.add_participant }).click();
    await expect(addDialog).toBeVisible();
    await pick(addDialog, PATIENT.name);
    await addDialog.getByRole("button", { name: RU_STAFF.add, exact: true }).click();
    await expect(addDialog.getByText(RU_STAFF.cannot_add.replace("{names}", BILLING.name), { exact: true })).toBeVisible();
    await expect(pickerRow(addDialog, PATIENT.name).getByText(RU_STAFF.not_allowed)).toBeVisible();
    await shot(pm, "c2-add-patient-refused.png");
    await pm.keyboard.press("Escape");
    await expect(addDialog).toHaveCount(0);
    await expect(overlay(pm)).toBeVisible();
    // Nothing changed: still Billing and the manager, the patient was not rung.
    await expect(overlay(pm).locator("figure")).toHaveCount(2);
    await expect(overlay(pm).getByText(PATIENT.name)).toHaveCount(0);

    // (7) The staff leave one by one; the last one closes the call.
    await leave(pm);
    await expectNoLiveCapture(pm, "manager");
    await leave(bl);
    await expectNoLiveCapture(bl, "billing");
    for (const page of [bl, pm, ip]) await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);

    await expect(bl).toHaveURL(/\/video-calls/);
    await expectNewestRecent(bl, "billing", { names: [PM.name, INTERPRETER.name], outgoing: true, outcome: "length" });
    await shot(bl, "c2-recent-billing.png");
    await pm.goto("/video-calls");
    await expectNewestRecent(pm, "manager", { names: [BILLING.name, INTERPRETER.name], outgoing: false, outcome: "length" });
    await ip.goto("/video-calls");
    await expectNewestRecent(ip, "interpreter", {
      names: [BILLING.name, PM.name],
      outgoing: false,
      outcome: RU_STAFF.outcome_declined,
    });
    await shot(ip, "c2-recent-interpreter-declined.png");
    expect(callErrors(), "call errors in the console").toEqual([]);
  } finally {
    await closeAll([billing, manager, interpreter]);
  }
});

test("the manager rings the patient and the interpreter from the menu, then adds the interpreter to a chat call", async ({
  browser,
}) => {
  test.setTimeout(480_000);
  requireLocalStack();
  const manager = await signIn(browser, PM.email);
  const patient = await signIn(browser, PATIENT.email);
  const interpreter = await signIn(browser, INTERPRETER.email);
  const callErrors = watchConsole([
    ["pm", manager],
    ["patient", patient],
    ["interpreter", interpreter],
  ]);
  const pm = manager.page;
  const pt = patient.page;
  const ip = interpreter.page;
  try {
    await pt.goto("/");
    await ip.goto("/");

    // Part A: a conference with the patient from the menu.
    await openVideoCallsFromMenu(pm);
    expect(await activeCalls(pm)).toEqual([]);
    await ringFromMenu(pm, [PATIENT.name, INTERPRETER.name]);
    await enter(pm);
    await answer(ip, PM.name);
    await answer(pt, PM.name);
    await expectTiles(pm, "manager", 3, [PATIENT.name, INTERPRETER.name]);
    await expectTiles(ip, "interpreter", 3, [PM.name, PATIENT.name]);
    await expectTiles(pt, "patient", 3, [PM.name, INTERPRETER.name]);
    await expect(overlay(pt).getByRole("button", { name: RU_STAFF.add_participant }), "the patient adds nobody").toHaveCount(0);
    await shot(pt, "c3a-patient-three-tiles.png");
    // The interpreter leaves; manager and patient go on.
    await leave(ip);
    await expectNoLiveCapture(ip, "interpreter");
    await expectTiles(pm, "manager", 2, [PATIENT.name]);
    await expectTiles(pt, "patient", 2, [PM.name]);
    await endForAll(pm);
    await expectNoLiveCapture(pm, "manager");
    await expectNoLiveCapture(pt, "patient", 30_000);
    for (const page of [pm, pt, ip]) await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);
    await expectNewestRecent(pm, "manager", { names: [PATIENT.name, INTERPRETER.name], outgoing: true, outcome: "length" });

    // Part B: a chat call, then «Добавить участника».
    await pm.goto(`/chat?peer=${encodeURIComponent(PATIENT.id)}`);
    const callButton = pm.getByRole("main").getByRole("button", { name: RU.call, exact: true });
    await expect(callButton).toBeEnabled();
    await callButton.click();
    await enter(pm);
    await answer(pt, PM.name);
    await expectTiles(pm, "manager", 2, [PATIENT.name]);

    await overlay(pm).getByRole("button", { name: RU_STAFF.add_participant }).click();
    const addDialog = pm.getByRole("dialog", { name: RU_STAFF.add_participant });
    await expect(addDialog).toBeVisible();
    // The dialog sits above the expanded call: its middle is the dialog, not the call.
    const onTop = await addDialog.evaluate((node) => {
      const box = node.getBoundingClientRect();
      const hit = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
      return hit !== null && node.contains(hit);
    });
    expect(onTop, "the add dialog is the top layer").toBe(true);
    await shot(pm, "c3b-add-dialog-over-call.png");
    await pm.keyboard.press("Escape");
    await expect(addDialog).toHaveCount(0);
    await expect(overlay(pm)).toBeVisible();
    await overlay(pm).getByRole("button", { name: RU_STAFF.add_participant }).click();
    await pick(addDialog, INTERPRETER.name);
    await addDialog.getByRole("button", { name: RU_STAFF.add, exact: true }).click();
    await expect(addDialog).toHaveCount(0);
    await expect(overlay(pm).getByText(`${INTERPRETER.name} · ${RU.calling}`)).toBeVisible({ timeout: 15_000 });

    // The added person's card names the adder; three tiles everywhere.
    await answer(ip, PM.name);
    await expectTiles(pm, "manager", 3, [PATIENT.name, INTERPRETER.name]);
    await expectTiles(ip, "interpreter", 3, [PM.name, PATIENT.name]);
    await expectTiles(pt, "patient", 3, [PM.name, INTERPRETER.name]);
    await shot(pm, "c3b-manager-expanded-three.png");

    // The manager leaves: the interpreter (staff) is still there, so the call goes on.
    await leave(pm);
    await expectNoLiveCapture(pm, "manager");
    await expectTiles(ip, "interpreter", 2, [PATIENT.name]);
    await expectTiles(pt, "patient", 2, [INTERPRETER.name]);
    await endForAll(ip);
    await expectNoLiveCapture(ip, "interpreter");
    await expectNoLiveCapture(pt, "patient", 30_000);
    for (const page of [pm, pt, ip]) await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);
    expect(callErrors(), "call errors in the console").toEqual([]);
  } finally {
    await closeAll([manager, patient, interpreter]);
  }
});

test("a cancelled start leaves nothing running; an ignored call does not ring again after the ring window and can be joined", async ({
  browser,
}) => {
  test.setTimeout(480_000);
  requireLocalStack();
  const manager = await signIn(browser, PM.email);
  const teamlead = await signIn(browser, TEAMLEAD.email);
  const interpreter = await signIn(browser, INTERPRETER.email);
  const callErrors = watchConsole([
    ["pm", manager],
    ["teamlead", teamlead],
    ["interpreter", interpreter],
  ]);
  const pm = manager.page;
  const tl = teamlead.page;
  let ip = interpreter.page;
  try {
    await tl.goto("/");
    await ip.goto("/video-calls");

    // (5) «Позвонить», then cancel the camera check.
    await openVideoCallsFromMenu(pm);
    expect(await activeCalls(pm)).toEqual([]);
    // The recent list before the start (earlier tests' calls, or none).
    await expect(pm.getByText(RU_STAFF.no_calls).or(recentRows(pm).first())).toBeVisible({ timeout: 20_000 });
    const countBefore = await recentRows(pm).count();
    const newestBefore = countBefore > 0 ? await recentRows(pm).first().textContent() : null;
    const prejoin = await ringFromMenu(pm, [TEAMLEAD.name]);
    await prejoin.press("Escape");
    await expect(prejoin).toHaveCount(0);
    await expect(panel(pm)).toHaveCount(0);
    await expect.poll(() => activeCalls(pm), { timeout: 15_000 }).toEqual([]);
    await expect(pm.getByRole("heading", { name: RU_STAFF.running_now }), "no «Сейчас идёт»").toHaveCount(0);
    // A start that never rang is not a recent call, not even «Идёт».
    await pm.reload();
    await expect(pm.getByText(RU_STAFF.no_calls).or(recentRows(pm).first())).toBeVisible({ timeout: 20_000 });
    await expect(recentRows(pm), "the cancelled start is not listed").toHaveCount(countBefore);
    if (newestBefore) await expect(recentRows(pm).first()).toHaveText(newestBefore);
    await expect(recentRows(pm).filter({ hasText: RU_STAFF.outcome_open })).toHaveCount(0);
    await shot(pm, "c4-cancelled-start.png");
    await expect(tl.getByTestId("incoming-video-call"), "the cancelled start rang nobody").toHaveCount(0);

    // (6) A conference the interpreter ignores.
    await ringFromMenu(pm, [TEAMLEAD.name, INTERPRETER.name]);
    await enter(pm);
    const staffJoinedAt = Date.now();
    await expect(ip.getByTestId("incoming-video-call")).toBeVisible({ timeout: 30_000 });
    await answer(tl, PM.name);
    await expectTiles(pm, "manager", 2, [TEAMLEAD.name]);
    // The card goes after its ring time, unanswered.
    await expect(ip.getByTestId("incoming-video-call")).toHaveCount(0, { timeout: 60_000 });
    // A reload of the same tab right after the card went, still inside the
    // 2-minute window: the tab remembers it rang this call, so no new card.
    expect(Date.now() - staffJoinedAt, "still inside the ring window").toBeLessThan(100_000);
    await ip.reload();
    await expect(ip.getByRole("button", { name: RU_STAFF.join, exact: true })).toBeVisible({ timeout: 20_000 });
    await ip.waitForTimeout(12_000);
    await expect(ip.getByTestId("incoming-video-call"), "a same-tab reload does not ring again").toHaveCount(0);
    const wait = AFTER_RING_WINDOW_MS - (Date.now() - staffJoinedAt);
    if (wait > 0) await ip.waitForTimeout(wait);
    await shot(pm, "c4-manager-ignored-no-answer.png");
    await expect(overlay(pm).getByText(`${INTERPRETER.name} · ${RU.participant_no_answer}`)).toBeVisible();

    // A reload, then a fresh tab: neither rings; «Сейчас идёт» offers «Присоединиться».
    await ip.reload();
    await expect(ip).toHaveURL(/\/video-calls(\?|$)/);
    const join = ip.getByRole("button", { name: RU_STAFF.join, exact: true });
    await expect(join).toBeVisible({ timeout: 20_000 });
    await ip.close();
    ip = await interpreter.context.newPage();
    await ip.goto("/video-calls");
    const freshJoin = ip.getByRole("button", { name: RU_STAFF.join, exact: true });
    await expect(freshJoin).toBeVisible({ timeout: 20_000 });
    // Two polls (10 s each) without a ringing card.
    await ip.waitForTimeout(22_000);
    await expect(ip.getByTestId("incoming-video-call"), "no new ringing card after the ring window").toHaveCount(0);
    await shot(ip, "c4-interpreter-join-row.png");
    await freshJoin.click();
    await enter(ip);
    await expectTiles(ip, "interpreter", 3, [PM.name, TEAMLEAD.name]);
    await expectTiles(pm, "manager", 3, [TEAMLEAD.name, INTERPRETER.name]);

    await endForAll(pm);
    for (const [who, page] of [
      ["manager", pm],
      ["teamlead", tl],
      ["interpreter", ip],
    ] as const) {
      await expectNoLiveCapture(page, who, 30_000);
      await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);
    }
    await expectNewestRecent(ip, "interpreter", { names: [PM.name, TEAMLEAD.name], outgoing: false, outcome: "length" });
    expect(callErrors(), "call errors in the console").toEqual([]);
  } finally {
    await closeAll([manager, teamlead, interpreter]);
  }
});

test("«Позвонить ещё раз»: a colleague who declined is rung again, gets the card and answers", async ({ browser }) => {
  test.setTimeout(300_000);
  requireLocalStack();
  const manager = await signIn(browser, PM.email);
  const teamlead = await signIn(browser, TEAMLEAD.email);
  const interpreter = await signIn(browser, INTERPRETER.email);
  const callErrors = watchConsole([
    ["pm", manager],
    ["teamlead", teamlead],
    ["interpreter", interpreter],
  ]);
  const pm = manager.page;
  const tl = teamlead.page;
  const ip = interpreter.page;
  try {
    await tl.goto("/");
    await ip.goto("/");
    await openVideoCallsFromMenu(pm);
    expect(await activeCalls(pm)).toEqual([]);
    await ringFromMenu(pm, [TEAMLEAD.name, INTERPRETER.name]);
    await enter(pm);
    const rungAt = Date.now();
    await answer(tl, PM.name);

    // The interpreter declines.
    const card = ip.getByTestId("incoming-video-call");
    await expect(card).toBeVisible({ timeout: 30_000 });
    await card.getByRole("button", { name: RU.decline }).click();
    await expect(card).toHaveCount(0);
    await expectTiles(pm, "manager", 2, [TEAMLEAD.name]);
    const row = overlay(pm).getByRole("listitem").filter({ hasText: `${INTERPRETER.name} · ${RU.participant_declined}` });
    await expect(row).toBeVisible({ timeout: 20_000 });

    // Thirty seconds after the ring the manager may ring again.
    const ringAgain = row.getByRole("button", { name: RU_STAFF.ring_again, exact: true });
    const wait = 31_000 - (Date.now() - rungAt);
    if (wait > 0) await pm.waitForTimeout(wait);
    await expect(ringAgain).toBeVisible({ timeout: 10_000 });
    await shot(pm, "c5-ring-again-button.png");
    await ringAgain.click();
    await expect(overlay(pm).getByText(`${INTERPRETER.name} · ${RU.calling}`)).toBeVisible({ timeout: 15_000 });

    // The same tab that declined gets a new card naming the manager, and answers.
    await answer(ip, PM.name);
    await expectTiles(pm, "manager", 3, [TEAMLEAD.name, INTERPRETER.name]);
    await expectTiles(ip, "interpreter", 3, [PM.name, TEAMLEAD.name]);
    await expect(overlay(pm).getByRole("button", { name: RU_STAFF.ring_again })).toHaveCount(0);

    await endForAll(pm);
    for (const [who, page] of [
      ["manager", pm],
      ["teamlead", tl],
      ["interpreter", ip],
    ] as const) {
      await expectNoLiveCapture(page, who, 30_000);
      await expect.poll(() => activeCalls(page), { timeout: 30_000 }).toEqual([]);
    }
    expect(callErrors(), "call errors in the console").toEqual([]);
  } finally {
    await closeAll([manager, teamlead, interpreter]);
  }
});
