import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { VideoCallParticipant, VideoCallParticipantState } from "@/lib/video-call/api";
import type { VideoCallSnapshot } from "@/lib/video-call/call-store";

import { VideoCallOverlayView } from "./video-call-overlay";
import { ME, PEER, buttonNames, makeCall, makeScreen, makeTile } from "./video-call-test-fixtures";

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
