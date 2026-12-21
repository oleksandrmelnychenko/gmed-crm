import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { IncomingVideoCallView } from "./incoming-video-call";
import { ME, PEER, buttonNames, makeCall, makeScreen } from "./video-call-test-fixtures";

const RINGING = makeCall({ id: "call-9", state: "ringing", initiator_user_id: ME });

describe("IncomingVideoCallView", () => {
  it("the_incoming_card_offers_answer_and_decline", () => {
    const screen = makeScreen({ phase: "idle", call: null, tiles: [], connectedAt: null, incoming: [RINGING] }, { meId: PEER, isStaff: false, portal: true, lang: "de" });
    const html = renderToStaticMarkup(<IncomingVideoCallView screen={screen} />);
    expect(html).toContain('role="alertdialog"');
    expect(html).toContain("Videoanruf mit GMED");
    expect(html).toContain("Testa Muster");
    expect(html).toContain("GMED");
    const names = buttonNames(html);
    expect([...names].sort()).toEqual(["Ablehnen", "Annehmen"]);
    // The answer is the primary action.
    expect(html).toMatch(/<button\b[^>]*data-variant="default"[^>]*aria-label="Annehmen"|<button\b[^>]*aria-label="Annehmen"[^>]*data-variant="default"/);
  });

  it("shows the caller's role to staff", () => {
    const screen = makeScreen(
      {
        phase: "idle",
        call: null,
        tiles: [],
        incoming: [makeCall({ id: "call-8", state: "ringing", initiator_user_id: "u-x", participants: [
          { user_id: "u-x", name: "Kolleg Beispiel", role: "billing", is_staff: true, state: "present", invited_by: "u-x", invited_at: "2026-12-13T10:00:00Z" },
          { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "invited", invited_by: "u-x", invited_at: "2026-12-13T10:00:00Z" },
        ] })],
      },
    );
    const html = renderToStaticMarkup(<IncomingVideoCallView screen={screen} />);
    expect(html).toContain("Видеозвонок");
    expect(html).toContain("Kolleg Beispiel");
    expect(html).toContain("Бухгалтерия");
    expect([...buttonNames(html)].sort()).toEqual(["Ответить", "Отклонить"]);
  });

  it("renders nothing without a ringing call or while in another call", () => {
    expect(renderToStaticMarkup(<IncomingVideoCallView screen={makeScreen({ phase: "idle", call: null, incoming: [] })} />)).toBe("");
    expect(renderToStaticMarkup(<IncomingVideoCallView screen={makeScreen({ incoming: [RINGING] })} />)).toBe("");
  });

  it("is shown over the camera check of another call", () => {
    const html = renderToStaticMarkup(<IncomingVideoCallView screen={makeScreen({ phase: "prejoin", incoming: [RINGING] })} />);
    expect([...buttonNames(html)].sort()).toEqual(["Ответить", "Отклонить"]);
  });
});
