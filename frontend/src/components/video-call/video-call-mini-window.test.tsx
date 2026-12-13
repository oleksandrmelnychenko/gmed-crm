import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { VideoCallSnapshot } from "@/lib/video-call/call-store";

import { VideoCallMiniWindowView } from "./video-call-mini-window";
import { ME, buttonNames, makeCall, makeScreen, makeTile } from "./video-call-test-fixtures";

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
    expect(mini({ view: "expanded" })).toBe("");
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

  it("names a reconnect in words", () => {
    expect(mini({ phase: "reconnecting" })).toContain("Соединение восстанавливается");
  });
});
