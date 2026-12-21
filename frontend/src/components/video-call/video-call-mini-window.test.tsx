import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { VideoCallSnapshot } from "@/lib/video-call/call-store";
import { miniWindowTile } from "@/lib/video-call/view-model";

import { mountElement } from "./test-react-mount";
import { VideoCallMiniWindowView } from "./video-call-mini-window";
import { ME, buttonNames, makeCall, makeScreen, makeTile } from "./video-call-test-fixtures";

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
  return Object.fromEntries(["Maximize2", "Mic", "MicOff", "PhoneOff", "Volume2", "LoaderCircle"].map((name) => [name, icon(name)]));
});

function mini(snapshot: Partial<VideoCallSnapshot>, lang: "ru" | "de" = "ru") {
  return renderToStaticMarkup(<VideoCallMiniWindowView screen={makeScreen(snapshot, { lang })} />);
}

describe("VideoCallMiniWindowView", () => {
  it("the_mini_window_always_has_leave", () => {
    const states: Partial<VideoCallSnapshot>[] = [
      {},
      { phase: "reconnecting" },
      { call: makeCall({ state: "ringing" }) },
      { tiles: [] },
      { tiles: [makeTile({ key: `${ME}:camera`, userId: ME, isLocal: true })] },
      { sharing: true },
      { audioBlocked: true },
      { micOn: false, camOn: false },
    ];
    for (const state of states) {
      const names = buttonNames(mini(state));
      expect(names, JSON.stringify(state)).toContain("Выйти");
      expect(names, JSON.stringify(state)).toContain("Развернуть");
    }
    expect(buttonNames(mini({}, "de"))).toContain("Verlassen");
  });

  it("is hidden while expanded and outside a connected call", () => {
    const expanded = mini({ view: "expanded" });
    expect(expanded).toContain("<video");
    expect(expanded).toContain('hidden=""');
    expect(expanded).toContain('inert=""');
    expect(expanded).not.toContain('data-testid="video-call-mini-window"');
    expect(mini({ phase: "connecting" })).toBe("");
    expect(mini({ phase: "prejoin" })).toBe("");
    expect(mini({ phase: "idle", call: null })).toBe("");
  });

  it("shows the other person's picture, else their initials", () => {
    expect(mini({})).toContain("<video");
    const alone = mini({ tiles: [makeTile({ key: `${ME}:camera`, userId: ME, isLocal: true })] });
    expect(alone).not.toContain("<video");
    expect(alone).toContain("PP");
  });

  it("has a finger-sized microphone button where the top bar has none", () => {
    const button = (html: string, name: string) => html.match(new RegExp(`<button\\b[^>]*aria-label="${name}"[^>]*>`))?.[0] ?? "";
    const on = button(mini({}), "Микрофон");
    expect(on).toContain('aria-pressed="true"');
    expect(on).toMatch(/size-11/);
    expect(on).toContain("sm:hidden");
    expect(button(mini({ micOn: false }), "Микрофон выключен")).toContain('aria-pressed="false"');

    vi.stubGlobal("window", { innerWidth: 390, innerHeight: 844, addEventListener: vi.fn(), removeEventListener: vi.fn() });
    const screen = makeScreen({});
    const root = mountElement(<VideoCallMiniWindowView screen={screen} />);
    const press = root.find((el) => el.type === "button" && el.props["aria-label"] === "Микрофон")!;
    (press.props.onClick as () => void)();
    expect(screen.actions.toggleMic).toHaveBeenCalledOnce();
    root.unmount();
    vi.unstubAllGlobals();
  });

  it("shows a shared screen first, else the person who speaks", () => {
    const a = makeTile({ key: "a:camera", userId: "a", name: "Erste Person" });
    const b = makeTile({ key: "b:camera", userId: "b", name: "Zweite Person" });
    const screen = makeTile({ key: "a:screen", userId: "a", kind: "screen" });
    expect(miniWindowTile({ tiles: [a, b] })).toBe(a);
    expect(miniWindowTile({ tiles: [a, b], speakerId: "b" })).toBe(b);
    expect(miniWindowTile({ tiles: [a, b, screen], speakerId: "b" })).toBe(screen);
    expect(miniWindowTile({ tiles: [a, b], speakerId: "gone" })).toBe(a);
  });

  it("names a reconnect in words", () => {
    expect(mini({ phase: "reconnecting" })).toContain("Соединение восстанавливается");
  });

  it("names the own states in words, only those that apply", () => {
    const states = (html: string) => [...html.matchAll(/data-call-state="[^"]*"[^>]*>([^<]*)</g)].map((match) => match[1]);
    expect(states(mini({}))).toEqual([]);
    expect(states(mini({ micOn: false }))).toEqual(["Микрофон выключен"]);
    expect(states(mini({ phase: "reconnecting", micOn: false, camOn: false, sharing: true }))).toEqual([
      "Соединение восстанавливается",
      "Микрофон выключен",
      "Камера выключена",
      "Вы показываете экран",
    ]);
    expect(states(mini({ camOn: false }, "de"))).toEqual(["Kamera aus"]);
  });
});
