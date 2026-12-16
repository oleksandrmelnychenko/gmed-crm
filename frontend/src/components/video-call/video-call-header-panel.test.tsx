import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { VideoCallHeaderPanelView } from "./video-call-header-panel";
import { VideoCallMiniWindowView } from "./video-call-mini-window";
import { VideoCallOverlayView } from "./video-call-overlay";
import { buttonNames, makeCall, makeScreen } from "./video-call-test-fixtures";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, className }: ComponentProps<"div">) => <div className={className}>{children}</div>,
  DialogTitle: ({ children, className }: { children?: ReactNode; className?: string }) => <h2 className={className}>{children}</h2>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
}));

const NOW = 1_000 + 65_000;

function panel(screen = makeScreen()) {
  return renderToStaticMarkup(<VideoCallHeaderPanelView screen={screen} now={NOW} />);
}

describe("VideoCallHeaderPanelView", () => {
  it("the_header_panel_names_a_muted_microphone_in_words", () => {
    const muted = buttonNames(panel(makeScreen({ micOn: false, camOn: false })));
    expect(muted).toContain("Микрофон выключен");
    expect(muted).toContain("Камера выключена");
    expect(muted).not.toContain("Микрофон");

    const live = buttonNames(panel(makeScreen({ micOn: true })));
    expect(live).toContain("Микрофон");
    expect(live).not.toContain("Микрофон выключен");

    const de = buttonNames(panel(makeScreen({ micOn: false }, { lang: "de" })));
    expect(de).toContain("Mikrofon aus");
  });

  it("an off microphone, an off camera and a running share look different, not only by glyph", () => {
    const variantOf = (html: string, name: string) =>
      new RegExp(`<button[^>]*data-variant="([a-z]+)"[^>]*aria-label="${name}"`).exec(html)?.[1] ??
      new RegExp(`<button[^>]*aria-label="${name}"[^>]*data-variant="([a-z]+)"`).exec(html)?.[1];
    const normal = panel(makeScreen({ micOn: true, camOn: true, sharing: false }));
    expect(variantOf(normal, "Микрофон")).toBe("ghost");
    expect(variantOf(normal, "Камера")).toBe("ghost");
    expect(variantOf(normal, "Экран")).toBe("ghost");
    const off = panel(makeScreen({ micOn: false, camOn: false, sharing: true }));
    expect(variantOf(off, "Микрофон выключен")).toBe("destructive");
    expect(variantOf(off, "Камера выключена")).toBe("destructive");
    expect(variantOf(off, "Остановить показ")).toBe("default");
  });

  it("shows the other person, the duration and every control while connected", () => {
    const html = panel();
    expect(html).toContain("Probe Patientin");
    // Below 1536 px the name is read out only: shown, it took the room of the logo (1024 px) and of the page title (1280 px).
    expect(html).toMatch(/<span title="Probe Patientin" class="sr-only [^"]*min-\[1536px\]:not-sr-only[^"]*">Probe Patientin<\/span>/);
    expect(html).toContain("01:05");
    // Room for up to 4 h ("3:59:59") without the panel growing.
    expect(html).toContain("min-w-[6ch]");
    // Worded buttons only from 1920 px: at 1536 they squeezed the logo while sharing (live run 2026-12-14).
    expect(html).toContain('<span class="hidden min-[1920px]:inline">Выйти</span>');
    expect(html).not.toContain("2xl:");
    expect(buttonNames(html)).toEqual(
      expect.arrayContaining(["Микрофон", "Камера", "Экран", "Развернуть", "Выйти"]),
    );
  });

  it("offers the notes to staff only", () => {
    const overlay = (options: Parameters<typeof makeScreen>[1]) =>
      buttonNames(renderToStaticMarkup(<VideoCallOverlayView screen={makeScreen({ view: "expanded" }, options)} now={NOW} />));
    expect(buttonNames(panel())).toContain("Заметки");
    expect(overlay({})).toContain("Заметки");
    const portal = { portal: true, isStaff: false };
    expect(buttonNames(panel(makeScreen({}, portal)))).not.toContain("Заметки");
    expect(overlay(portal)).not.toContain("Заметки");
  });

  it("offers only leave while ringing out", () => {
    const html = panel(makeScreen({ call: makeCall({ state: "ringing" }) }));
    expect(html).toContain("Вызов…");
    expect(buttonNames(html)).toEqual(["Выйти"]);
  });

  it("names the screen share in words and offers to stop it", () => {
    const html = panel(makeScreen({ sharing: true }));
    expect(html).toContain("Вы показываете экран");
    // Read out, never shown: shown in words it pushed the top bar past 1536 px (live run 2026-12-14).
    expect(html).toContain('<span class="sr-only">Вы показываете экран</span>');
    expect(buttonNames(html)).toContain("Остановить показ");
    expect(buttonNames(html)).not.toContain("Экран");
  });

  it("the_header_panel_offers_return_for_a_resumable_call", () => {
    const html = panel(makeScreen({ phase: "idle", call: null, tiles: [], connectedAt: null, resumable: makeCall() }));
    expect(buttonNames(html)).toEqual(["Вернуться в звонок"]);
  });

  it("renders nothing while idle without a call to return to", () => {
    expect(panel(makeScreen({ phase: "idle", call: null, tiles: [], connectedAt: null }))).toBe("");
  });

  it("names the second and further people as +N", () => {
    const call = makeCall({
      kind: "group",
      participants: [
        ...makeCall().participants,
        { user_id: "u-3", name: "Dritte Person", role: "interpreter", is_staff: true, state: "present", invited_by: "u-staff-1", invited_at: "2026-12-13T10:00:00Z" },
      ],
    });
    expect(panel(makeScreen({ call }))).toContain("Probe Patientin +1");
  });

  it("blocked_audio_shows_enable_audio_in_panel_and_mini_window", () => {
    const screen = makeScreen({ audioBlocked: true });
    expect(buttonNames(panel(screen))).toContain("Включить звук");
    expect(buttonNames(renderToStaticMarkup(<VideoCallMiniWindowView screen={screen} />))).toContain("Включить звук");
    const expanded = makeScreen({ audioBlocked: true, view: "expanded" });
    expect(buttonNames(renderToStaticMarkup(<VideoCallOverlayView screen={expanded} now={NOW} />))).toContain("Включить звук");

    const unblocked = makeScreen({ audioBlocked: false });
    expect(buttonNames(panel(unblocked))).not.toContain("Включить звук");
    expect(buttonNames(renderToStaticMarkup(<VideoCallMiniWindowView screen={unblocked} />))).not.toContain("Включить звук");
  });

  it("there_is_no_screen_button_without_screen_capture", () => {
    const screen = makeScreen({ canShareScreen: false });
    const expanded = makeScreen({ canShareScreen: false, view: "expanded" });
    const views = [
      panel(screen),
      renderToStaticMarkup(<VideoCallMiniWindowView screen={screen} />),
      renderToStaticMarkup(<VideoCallOverlayView screen={expanded} now={NOW} />),
    ];
    for (const html of views) {
      expect(buttonNames(html)).not.toContain("Экран");
      expect(buttonNames(html)).not.toContain("Остановить показ");
    }
    // With screen capture both the panel and the overlay offer it.
    expect(buttonNames(panel(makeScreen()))).toContain("Экран");
    expect(buttonNames(renderToStaticMarkup(<VideoCallOverlayView screen={makeScreen({ view: "expanded" })} now={NOW} />))).toContain("Экран");
  });
});
