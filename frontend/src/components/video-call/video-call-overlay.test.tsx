import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { VideoCallSnapshot } from "@/lib/video-call/call-store";

import { VideoCallOverlayView } from "./video-call-overlay";
import { ME, buttonNames, makeCall, makeScreen, makeTile } from "./video-call-test-fixtures";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, className }: ComponentProps<"div">) => <div className={className}>{children}</div>,
  DialogTitle: ({ children, className }: { children?: ReactNode; className?: string }) => <h2 className={className}>{children}</h2>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
}));

function overlay(snapshot: Partial<VideoCallSnapshot>, options: { portal?: boolean; lang?: "ru" | "de" | "en" } = {}) {
  return renderToStaticMarkup(
    <VideoCallOverlayView screen={makeScreen({ view: "expanded", ...snapshot }, options)} now={61_000} />,
  );
}

describe("VideoCallOverlayView", () => {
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
});
