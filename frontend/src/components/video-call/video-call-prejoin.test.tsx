import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { VideoCallSnapshot } from "@/lib/video-call/call-store";

import { VideoCallPrejoinView, type PrejoinChoice } from "./video-call-prejoin";
import { PEER, buttonNames, makeCall, makeScreen } from "./video-call-test-fixtures";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, className }: ComponentProps<"div">) => <div className={className}>{children}</div>,
  DialogTitle: ({ children, className }: { children?: ReactNode; className?: string }) => <h2 className={className}>{children}</h2>,
  DialogHeader: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogFooter: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
}));

const CHOICE: PrejoinChoice = { camera: "", microphone: "" };

function prejoin(
  snapshot: Partial<VideoCallSnapshot>,
  options: { isStaff?: boolean; portal?: boolean; lang?: "ru" | "de" | "en" | "es"; previewDenied?: boolean; previewMissing?: boolean; choice?: PrejoinChoice; entering?: boolean } = {},
) {
  const screen = makeScreen(
    { phase: "prejoin", tiles: [], connectedAt: null, micOn: false, camOn: false, ...snapshot },
    { isStaff: options.isStaff, portal: options.portal, lang: options.lang, meId: options.isStaff === false ? PEER : undefined },
  );
  return renderToStaticMarkup(
    <VideoCallPrejoinView
      screen={screen}
      choice={options.choice ?? CHOICE}
      previewDenied={options.previewDenied ?? false}
      previewMissing={options.previewMissing}
      entering={options.entering}
      previewRef={() => undefined}
      onChoiceChange={() => undefined}
      onEnter={() => undefined}
      onRetry={() => undefined}
      onCancel={() => undefined}
      onLeave={() => undefined}
    />,
  );
}

function isDisabled(html: string, name: string): boolean {
  const tag = html.match(new RegExp(`<button\\b[^>]*aria-label="${name}"[^>]*>`))?.[0] ?? "";
  return /\sdisabled=""/.test(tag);
}

describe("VideoCallPrejoinView", () => {
  it("offers camera, microphone and the primary enter button to staff", () => {
    const html = prejoin({});
    expect(html).toContain("Камера");
    expect(html).toContain("Микрофон");
    expect(buttonNames(html)).toContain("Войти в звонок");
    expect(isDisabled(html, "Войти в звонок")).toBe(false);
    expect(html).not.toContain("Ожидаем сотрудника GMED");
  });

  it("the_prejoin_of_a_patient_waits_for_staff", () => {
    const waiting = prejoin({ waitingForStaff: true }, { isStaff: false, portal: true, lang: "de" });
    expect(waiting).toContain("Wir warten auf GMED");
    expect(isDisabled(waiting, "Anruf beitreten")).toBe(true);
    expect(waiting).toContain("Videoanruf mit GMED");

    const ready = prejoin({ waitingForStaff: false }, { isStaff: false, portal: true, lang: "de" });
    expect(ready).not.toContain("Wir warten auf GMED");
    expect(isDisabled(ready, "Anruf beitreten")).toBe(false);
  });

  it("a_device_without_a_camera_is_not_called_a_refusal", () => {
    const html = prejoin({}, { previewMissing: true });
    expect(html).toContain("Камера не найдена");
    expect(html).not.toContain("Браузер не дал доступ");
    expect(isDisabled(html, "Войти в звонок")).toBe(false);
  });

  it("a_refused_device_shows_the_error_and_retry", () => {
    const html = prejoin({ error: "device_denied" });
    expect(html).toContain("Браузер не дал доступ к камере или микрофону");
    expect(buttonNames(html)).toContain("Повторить");
    // Entering with the microphone only stays possible.
    expect(isDisabled(html, "Войти в звонок")).toBe(false);
    const micOnly = prejoin({ error: "device_denied" }, { choice: { camera: "off", microphone: "" } });
    expect(micOnly).toContain("Камера выключена");
    expect(isDisabled(micOnly, "Войти в звонок")).toBe(false);

    const preview = prejoin({}, { previewDenied: true });
    expect(preview).toContain("Браузер не дал доступ к камере или микрофону");
    expect(buttonNames(preview)).toContain("Повторить");
  });

  it("names a full call and a failed connection", () => {
    expect(prejoin({ error: "call_full" })).toContain("В звонке уже 6 участников");
    expect(prejoin({ error: "connect_failed" })).toContain("Не удалось подключиться к звонку");
  });

  it("keeps the enter button disabled while connecting and offers leave", () => {
    const html = prejoin({ phase: "connecting", call: makeCall() });
    expect(isDisabled(html, "Войти в звонок")).toBe(true);
    // The way out while joining is the call's «Выйти», inside the dialog.
    expect(buttonNames(html)).toContain("Выйти");
    expect(isDisabled(html, "Выйти")).toBe(false);
    expect(buttonNames(prejoin({}))).not.toContain("Выйти");
  });

  it("while entering after a refusal: no preview, devices and buttons fixed", () => {
    const idle = prejoin({ error: "device_denied" });
    expect(isDisabled(idle, "Камера")).toBe(false);
    const html = prejoin({ error: "device_denied" }, { entering: true });
    // The preview is not asked for the camera again while the room asks for it.
    expect(html).not.toContain("<video");
    expect(isDisabled(html, "Повторить")).toBe(true);
    expect(isDisabled(html, "Войти в звонок")).toBe(true);
    expect(isDisabled(html, "Камера")).toBe(true);
    expect(isDisabled(html, "Микрофон")).toBe(true);
  });
});
