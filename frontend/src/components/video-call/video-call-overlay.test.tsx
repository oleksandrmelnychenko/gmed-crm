import { createElement, type ComponentProps, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";
import type { VideoCallParticipant, VideoCallParticipantState } from "@/lib/video-call/api";
import type { VideoCallSnapshot } from "@/lib/video-call/call-store";

import { mountElement, textOf } from "./test-react-mount";
import { VideoCallOverlayView } from "./video-call-overlay";
import { ME, PEER, buttonNames, makeCall, makeScreen, makeTile } from "./video-call-test-fixtures";

vi.mock("react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react")>();
  const { wrapReactHooks } = await import("./test-react-mount");
  return wrapReactHooks(actual);
});

vi.mock("@base-ui/react/button", () => ({
  Button: ({ children, ...props }: ComponentProps<"button">) => <button {...props}>{children}</button>,
}));

vi.mock("lucide-react", () => {
  const icon = (name: string) => (props: ComponentProps<"svg">) => <svg data-icon={name} {...props} />;
  return Object.fromEntries(
    [
      "CheckIcon",
      "ChevronDownIcon",
      "Circle",
      "LoaderCircle",
      "Lock",
      "Maximize2",
      "MessageSquare",
      "Mic",
      "MicOff",
      "Minimize2",
      "MonitorOff",
      "MonitorUp",
      "NotebookPen",
      "Ellipsis",
      "PhoneOff",
      "Settings2",
      "Square",
      "UserPlus",
      "Video",
      "VideoOff",
      "Volume2",
      "X",
    ].map((name) => [name, icon(name)]),
  );
});

const toastErrorMock = vi.hoisted(() => vi.fn<(text: string) => void>());

vi.mock("@/components/ui/toast", () => ({
  toast: { error: toastErrorMock, info: vi.fn(), success: vi.fn() },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, className }: ComponentProps<"div">) => <div className={className}>{children}</div>,
  DialogTitle: ({ children, className }: { children?: ReactNode; className?: string }) => <h2 className={className}>{children}</h2>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
}));

vi.mock("@/components/ui/select-field", () => ({
  SelectField: (props: Record<string, unknown>) => createElement("select-field", props),
}));

function overlay(snapshot: Partial<VideoCallSnapshot>, options: { portal?: boolean; canChat?: boolean; lang?: "ru" | "de" | "en" } = {}) {
  return renderToStaticMarkup(
    <VideoCallOverlayView screen={makeScreen({ view: "expanded", ...snapshot }, options)} now={61_000} />,
  );
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function apiError(status: number, body: Record<string, unknown>): ApiRequestError {
  return new ApiRequestError("refused", {
    status,
    code: typeof body.error === "string" ? body.error : "http_error",
    body: body as never,
  });
}

const flush = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
};

afterEach(() => {
  toastErrorMock.mockReset();
});

describe("VideoCallOverlayView", () => {
  it("offers the shared thread to staff and portal attendees in a conference only", () => {
    const call = makeCall({ kind: "group", participants: people(3) });
    expect(buttonNames(overlay({ call }, { lang: "ru" }))).toContain("Чат конференции");
    expect(buttonNames(overlay({ call }, { portal: true, lang: "en" }))).toContain("Conference chat");
    const videoOnly = buttonNames(overlay({ call }, { portal: true, canChat: false, lang: "en" }));
    expect(videoOnly).not.toContain("Conference chat");
    expect(videoOnly).toContain("Leave");
    expect(buttonNames(overlay({ call: makeCall() }, { lang: "ru" }))).not.toContain("Чат конференции");
  });

  it("marks the camera of whoever speaks, not a shared screen", () => {
    const tiles = [makeTile(), makeTile({ key: `${PEER}:screen`, kind: "screen" }), makeTile({ key: `${ME}:camera`, userId: ME, isLocal: true })];
    expect(overlay({ tiles }).match(/data-speaking/g)).toBeNull();
    expect(overlay({ tiles, speakingIds: [PEER] }).match(/data-speaking="true"/g)).toHaveLength(1);
  });

  it("the device select shows the device in use, also after a refused switch", () => {
    const devices = { cameras: [{ id: "c1", label: "Front" }, { id: "c2", label: "USB" }], microphones: [] };
    const screen = makeScreen({ view: "expanded", devices, devicesInUse: { camera: "c2" } });
    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);
    const open = root.find((el) => el.type === "button" && el.props.title === "Устройства")!;
    (open.props.onClick as () => void)();
    const select = () => root.find((el) => el.type === "select-field" && el.props["aria-label"] === "Камера")!;
    expect(select().props.value).toBe("c2");
    (select().props.onValueChange as (id: string) => void)("c1");
    expect(screen.actions.switchDevice).toHaveBeenCalledWith("camera", "c1");
    expect(select().props.value).toBe("c2");
    root.unmount();
  });

  it("shows extra controls without disconnecting and closes them on collapse", () => {
    const local = makeTile({ key: "me:camera", userId: ME, isLocal: true });
    const screen = makeScreen({ view: "expanded", tiles: [makeTile(), local] });
    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);
    const more = () => root.find((el) => el.type === "button" && el.props["aria-label"] === "Ещё")!;
    expect(root.find((el) => el.props["data-pair"] === "true")).toBeDefined();
    expect(more().props["aria-expanded"]).toBe(false);
    (more().props.onClick as () => void)();
    expect(more().props["aria-expanded"]).toBe(true);
    const panel = { ...screen, snapshot: { ...screen.snapshot, view: "panel" as const } };
    root.rerender(<VideoCallOverlayView screen={panel} now={62_000} />);
    root.rerender(<VideoCallOverlayView screen={screen} now={63_000} />);
    expect(more().props["aria-expanded"]).toBe(false);
    expect(screen.actions.leave).not.toHaveBeenCalled();
    expect(screen.actions.endForAll).not.toHaveBeenCalled();
    root.unmount();
  });

  it("starts with the remote screen, promotes its presenter and restores the grid when sharing stops", () => {
    const share = makeTile({ key: "presenter:screen", kind: "screen" });
    const camera = makeTile();
    const local = makeTile({ key: "me:camera", userId: ME, isLocal: true });
    const screen = makeScreen({ view: "expanded", tiles: [local, share, camera] });
    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);
    const main = () => root.find((el) => el.props["data-tile-mode"] === "main");
    const pick = (index: number) => {
      const controls = root.findAll((el) => el.type === "button" && String(el.props["aria-label"]).includes(" · "));
      (controls[index]!.props.onClick as () => void)();
    };
    expect(main()?.props["data-tile-kind"]).toBe("screen");
    expect(textOf(root.find((el) => el.props["data-tile-mode"] === "thumbnail")!)).toContain(camera.name);
    pick(1);
    expect(main()?.props["data-tile-kind"]).toBe("camera");
    pick(0);
    expect(root.find((el) => el.props["data-tile-mode"] === "solo")).toBeDefined();
    pick(0);
    pick(1);
    expect(main()?.props["data-tile-kind"]).toBe("screen");
    root.rerender(<VideoCallOverlayView screen={makeScreen({ view: "expanded", tiles: [local, camera] })} now={62_000} />);
    expect(root.findAll((el) => el.type === "figure")).toHaveLength(2);
    expect(main()).toBeUndefined();
    expect(screen.actions.leave).not.toHaveBeenCalled();
    root.unmount();
  });

  it("the_overlay_shows_end_for_all_only_with_can_end", () => {
    const allowed = buttonNames(overlay({ call: makeCall({ can_end: true }) }));
    expect(allowed).toContain("Завершить для всех");
    expect(allowed).toContain("Выйти");

    const notAllowed = buttonNames(overlay({ call: makeCall({ can_end: false }) }));
    expect(notAllowed).not.toContain("Завершить для всех");
    expect(notAllowed).toContain("Выйти");
  });

  it("offers every control and collapses instead of leaving", () => {
    const names = buttonNames(overlay({}));
    expect(names).toEqual(expect.arrayContaining(["Микрофон", "Камера", "Экран", "Устройства", "Выйти", "Свернуть"]));
  });

  it("labels tiles with name, role, own tile and muted devices in words", () => {
    const html = overlay({
      tiles: [
        makeTile({ micOn: false, camOn: false }),
        makeTile({ key: `${ME}:camera`, userId: ME, name: "Testa Muster", role: "patient_manager", isLocal: true }),
      ],
    });
    expect(html).toContain("Probe Patientin");
    expect(html).toContain("Пациент");
    expect(html).toContain("Вы");
    expect(html).toContain("Микрофон выключен");
    expect(html).toContain("Камера выключена");
  });

  it("shows a staff role as GMED in the portal", () => {
    const html = overlay(
      {
        tiles: [makeTile({ key: `${ME}:camera`, userId: ME, name: "Testa Muster", role: "patient_manager", isLocal: false })],
      },
      { portal: true, lang: "en" },
    );
    expect(html).toContain("GMED");
    expect(html).not.toContain("Patientenmanager");
  });

  it("is closed while collapsed", () => {
    expect(overlay({ view: "panel" })).toBe("");
  });

  it("the_overlay_offers_add_participant_to_present_staff_only", () => {
    const staff = buttonNames(overlay({}));
    expect(staff).toContain("Добавить участника");
    expect(addButton(overlay({}))).toContain('data-variant="default"');

    // The portal has no staff words and never adds anyone.
    const portal = buttonNames(overlay({}, { portal: true, lang: "en" }));
    expect(portal).not.toContain("Добавить участника");
    expect(portal).not.toContain("Add participant");

    // Still in the pre-join, or not yet present: nothing to add from.
    expect(buttonNames(overlay({ phase: "prejoin" }))).not.toContain("Добавить участника");
    const notPresent = makeCall({
      participants: [
        { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "invited", invited_by: "u-x", invited_at: "2026-12-13T10:00:00Z" },
        { user_id: PEER, name: "Probe Patientin", role: "patient", is_staff: false, state: "present", invited_by: "u-x", invited_at: "2026-12-13T10:00:00Z" },
      ],
    });
    expect(buttonNames(overlay({ call: notPresent }))).not.toContain("Добавить участника");

    expect(buttonNames(overlay({}, { lang: "de" }))).toContain("Teilnehmer hinzufügen");
  });

  it("add_participant_is_gone_at_six_people", () => {
    const five = makeCall({ kind: "group", participants: people(5) });
    expect(buttonNames(overlay({ call: five }))).toContain("Добавить участника");
    const six = makeCall({ kind: "group", participants: people(6) });
    expect(buttonNames(overlay({ call: six }))).not.toContain("Добавить участника");
    // A declined person no longer takes a place.
    const sixOneDeclined = makeCall({ kind: "group", participants: people(6, { 5: "declined" }) });
    expect(buttonNames(overlay({ call: sixOneDeclined }))).toContain("Добавить участника");
  });

  it("the_overlay_names_invited_and_declined_people_in_words", () => {
    const call = makeCall({ kind: "group", participants: people(4, { 2: "invited", 3: "declined" }) });
    const html = overlay({ call });
    expect(html).toContain("Kollegin 2 · Вызов…");
    expect(html).toContain("Kollegin 3 · Отклонено");
    expect(html).not.toContain("Kollegin 1 · ");

    const de = overlay({ call }, { lang: "de" });
    expect(de).toContain("Kollegin 3 · Abgelehnt");

    // Rung for more than two minutes without an answer: no longer «Вызов…».
    const old = makeCall({
      kind: "group",
      staff_joined_at: new Date(61_000 - 121_000).toISOString(),
      participants: people(3, { 2: "invited" }),
    });
    expect(overlay({ call: old })).toContain("Kollegin 2 · Без ответа");
    expect(overlay({ call: old })).not.toContain("Вызов…");
    expect(overlay({ call: old }, { lang: "de" })).toContain("Kollegin 2 · Nicht angenommen");

    // Added (or rung again) 10 s ago in that old call: rung again, by the server's invitation time.
    const added = makeCall({
      kind: "group",
      staff_joined_at: new Date(61_000 - 121_000).toISOString(),
      participants: people(3, { 2: "invited" }, { 2: new Date(61_000 - 10_000).toISOString() }),
    });
    expect(overlay({ call: added })).toContain("Kollegin 2 · Вызов…");
  });

  it("ring_again_is_a_text_button_next_to_declined_and_unanswered_people", () => {
    const ringAgain = (html: string) => html.match(/>Позвонить ещё раз</g)?.length ?? 0;
    // Kollegin 2 rang two minutes without an answer, Kollegin 3 declined.
    const old = makeCall({
      kind: "group",
      staff_joined_at: new Date(61_000 - 121_000).toISOString(),
      participants: people(4, { 2: "invited", 3: "declined" }),
    });
    const html = overlay({ call: old });
    expect(ringAgain(html)).toBe(2);
    expect(html).toMatch(/Kollegin 2 · Без ответа[\s\S]*?>Позвонить ещё раз</);
    expect(html).toMatch(/Kollegin 3 · Отклонено[\s\S]*?>Позвонить ещё раз</);
    expect(overlay({ call: old }, { lang: "de" })).toContain(">Erneut anrufen<");

    // Still ringing: nothing to ring again yet.
    const fresh = makeCall({
      kind: "group",
      staff_joined_at: new Date(61_000 - 10_000).toISOString(),
      participants: people(3, { 2: "invited" }),
    });
    expect(ringAgain(overlay({ call: fresh }))).toBe(0);

    // Never in the portal, never before I am in the call.
    expect(overlay({ call: old }, { portal: true, lang: "en" })).not.toContain("Ring again");
    expect(ringAgain(overlay({ call: old, phase: "reconnecting" }))).toBe(0);
  });

  it("six_people_fit_the_tile_grid", () => {
    const tiles = [0, 1, 2, 3, 4, 5].map((n) =>
      makeTile({ key: `u-${n}:camera`, userId: `u-${n}`, name: `Kollegin ${n}`, role: "billing", isLocal: n === 0 }),
    );
    const html = overlay({ call: makeCall({ kind: "group", participants: people(6) }), tiles });
    expect(html.match(/<figure\b/g)?.length).toBe(6);
    expect(html).toMatch(/class="grid [^"]*lg:grid-cols-3/);
  });
});

describe("VideoCallOverlayView ring-again interactions", () => {
  function ringAgainButtons(root: ReturnType<typeof mountElement>) {
    return root.findAll((el) => el.type === "button" && textOf(el).includes("Позвонить ещё раз"));
  }

  function makeRingableScreen() {
    const call = makeCall({
      kind: "group",
      staff_joined_at: new Date(61_000 - 121_000).toISOString(),
      participants: people(4, { 2: "invited", 3: "declined" }),
    });
    return makeScreen({ view: "expanded", call });
  }

  it("clicking_ring_again_tracks_concurrent_inflight_people_independently", async () => {
    const screen = makeRingableScreen();
    const first = deferred<void>();
    const second = deferred<void>();
    vi.mocked(screen.actions.ringAgain).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);
    expect(ringAgainButtons(root)).toHaveLength(2);
    expect(ringAgainButtons(root).map((b) => Boolean(b.props.disabled))).toEqual([false, false]);

    // Click Kollegin 2 (u-2): only u-2 is disabled.
    (ringAgainButtons(root)[0]!.props.onClick as () => void)();
    expect(screen.actions.ringAgain).toHaveBeenCalledWith("u-2");
    expect(ringAgainButtons(root).map((b) => Boolean(b.props.disabled))).toEqual([true, false]);

    // Click Kollegin 3 (u-3) while u-2 is still in flight: both are disabled.
    (ringAgainButtons(root)[1]!.props.onClick as () => void)();
    expect(screen.actions.ringAgain).toHaveBeenCalledWith("u-3");
    expect(ringAgainButtons(root).map((b) => Boolean(b.props.disabled))).toEqual([true, true]);

    // u-2 finishes first: u-2 re-enables while u-3 stays disabled.
    first.resolve();
    await flush();
    expect(ringAgainButtons(root).map((b) => Boolean(b.props.disabled))).toEqual([false, true]);

    // u-3 finishes: both enabled again.
    second.resolve();
    await flush();
    expect(ringAgainButtons(root).map((b) => Boolean(b.props.disabled))).toEqual([false, false]);
    expect(toastErrorMock).not.toHaveBeenCalled();
    root.unmount();
  });

  it("shows_error_toast_on_403_and_500_without_refreshing", async () => {
    const screen = makeRingableScreen();
    vi.mocked(screen.actions.ringAgain)
      .mockRejectedValueOnce(apiError(403, { error: "Forbidden", code: "video_call_not_present" }))
      .mockRejectedValueOnce(apiError(500, { error: "Internal Server Error" }));

    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);

    (ringAgainButtons(root)[0]!.props.onClick as () => void)();
    await vi.waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith("Сначала войдите в звонок");
    });
    expect(screen.actions.refresh).not.toHaveBeenCalled();

    (ringAgainButtons(root)[1]!.props.onClick as () => void)();
    await vi.waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith("Не удалось подключиться к звонку");
    });
    expect(screen.actions.refresh).not.toHaveBeenCalled();
    root.unmount();
  });

  it("silently_ignores_rung_recently_and_not_ringable_and_refreshes", async () => {
    const screen = makeRingableScreen();
    vi.mocked(screen.actions.ringAgain)
      .mockRejectedValueOnce(apiError(409, { error: "Conflict", code: "video_call_rung_recently" }))
      .mockRejectedValueOnce(apiError(409, { error: "Conflict", code: "video_call_not_ringable" }));

    const root = mountElement(<VideoCallOverlayView screen={screen} now={61_000} />);

    (ringAgainButtons(root)[0]!.props.onClick as () => void)();
    await flush();
    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(screen.actions.refresh).toHaveBeenCalledTimes(1);

    (ringAgainButtons(root)[1]!.props.onClick as () => void)();
    await flush();
    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(screen.actions.refresh).toHaveBeenCalledTimes(2);
    root.unmount();
  });
});

/** Invited before every staff join of these tests. */
const LONG_AGO = "1969-01-01T00:00:00Z";

/** Me (present) plus `count - 1` colleagues, present unless `states` says otherwise. */
function people(
  count: number,
  states: Record<number, VideoCallParticipantState> = {},
  invitedAt: Record<number, string> = {},
): VideoCallParticipant[] {
  return Array.from({ length: count }, (_, n) => ({
    user_id: n === 0 ? ME : `u-${n}`,
    name: n === 0 ? "Testa Muster" : `Kollegin ${n}`,
    role: n === 0 ? "patient_manager" : "billing",
    is_staff: true,
    state: states[n] ?? "present",
    invited_by: ME,
    invited_at: invitedAt[n] ?? LONG_AGO,
  }));
}

function addButton(html: string): string {
  return /<button[^>]*aria-label="Добавить участника"[^>]*>/.exec(html)?.[0] ?? "";
}
