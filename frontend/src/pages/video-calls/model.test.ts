import { describe, expect, it } from "vitest";

import type { CallablePerson, RecentVideoCall } from "@/lib/video-call/api";
import { videoCallStaffTexts } from "@/lib/video-call/texts";

import { canPick, formatCallLength, outcomeWord, videoCallsPageMode, type PickedPerson } from "./model";

/** Synthetic people only. */
const colleague = (id: string): CallablePerson => ({ id, name: `Kollegin ${id}`, role: "billing", is_staff: true });
const portal = (id: string): CallablePerson => ({ id, name: `Probe ${id}`, role: "patient", is_staff: false });
const picked = (person: CallablePerson): PickedPerson => ({ userId: person.id, isPortal: !person.is_staff, patientId: null });

function recent(overrides: Partial<RecentVideoCall>): RecentVideoCall {
  return {
    id: "call-1",
    kind: "direct",
    created_at: "2026-12-14T09:00:00Z",
    ended_at: "2026-12-14T09:10:00Z",
    outgoing: true,
    outcome: "answered",
    duration_seconds: 600,
    people: [{ user_id: "u-2", name: "Kollegin Zwei", role: "billing", is_staff: true }],
    ...overrides,
  };
}

describe("video calls page model", () => {
  it("no_more_than_five_people_and_one_portal_login_can_be_picked", () => {
    const four = ["a", "b", "c", "d"].map((id) => picked(colleague(id)));
    expect(canPick(four, colleague("e"), "many")).toBe(true);
    const five = [...four, picked(colleague("e"))];
    expect(canPick(five, colleague("f"), "many")).toBe(false);
    // A ticked person can always be unticked.
    expect(canPick(five, colleague("a"), "many")).toBe(true);

    const withPortal = [picked(colleague("a")), picked(portal("p1"))];
    expect(canPick(withPortal, portal("p2"), "many")).toBe(false);
    expect(canPick(withPortal, colleague("b"), "many")).toBe(true);
    expect(canPick(withPortal, portal("p1"), "many")).toBe(true);

    expect(canPick([], colleague("a"), "one")).toBe(true);
    expect(canPick([picked(colleague("a"))], colleague("b"), "one")).toBe(false);
    expect(canPick([picked(colleague("a"))], colleague("a"), "one")).toBe(true);
  });

  it("call_lengths_are_formatted", () => {
    expect(formatCallLength(59)).toBe("0:59");
    expect(formatCallLength(754)).toBe("12:34");
    expect(formatCallLength(3725)).toBe("1:02:05");
    expect(formatCallLength(0)).toBe("0:00");
  });

  it("each_outcome_but_answered_has_a_word", () => {
    const ru = videoCallStaffTexts("ru");
    expect(outcomeWord(recent({ outcome: "answered" }), ru)).toBeNull();
    expect(outcomeWord(recent({ outcome: "open", duration_seconds: null }), ru)).toBe("Идёт");
    expect(outcomeWord(recent({ outcome: "missed", duration_seconds: null }), ru)).toBe("Пропущен");
    expect(outcomeWord(recent({ outcome: "unanswered", duration_seconds: null }), ru)).toBe("Без ответа");
    expect(outcomeWord(recent({ outcome: "declined", duration_seconds: null }), ru)).toBe("Отклонён");
    expect(outcomeWord(recent({ outcome: "missed", duration_seconds: null }), videoCallStaffTexts("de"))).toBe("Verpasst");
  });

  it("without_video_the_page_redirects_home", () => {
    expect(videoCallsPageMode(false)).toBe("redirect");
    expect(videoCallsPageMode(true)).toBe("page");
  });
});
