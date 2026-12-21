import { describe, expect, it, vi } from "vitest";

import type { CallablePerson, RecentVideoCall, RecentVideoCallsPage } from "@/lib/video-call/api";
import { videoCallStaffTexts } from "@/lib/video-call/texts";

import {
  callAgain, canPick, formatCallLength, outcomeWord, videoCallsPageMode, withFreshFirstPage, withNextPage, type PickedPerson,
} from "./model";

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

describe("pages of the recent list", () => {
  const row = (id: string) => ({ id }) as RecentVideoCall;
  const cursor = (id: string) => ({ before: "2026-12-14T09:05:00Z", before_id: id });
  const page = (ids: string, next: string | null) => ({ calls: [...ids].map(row), next: next ? cursor(next) : null });
  const ids = (shown: RecentVideoCallsPage) => shown.calls.map((call) => call.id).join("");

  it("adds the next page without repeating a row", () => {
    const shown = withNextPage(page("abc", "c"), page("cde", "e"));
    expect(ids(shown)).toBe("abcde");
    expect(shown.next?.before_id).toBe("e");
  });

  it("keeps the older pages when the first one is read again", () => {
    const shown = withFreshFirstPage(page("abcdef", "f"), page("xab", "b"));
    expect(ids(shown)).toBe("xabcdef");
    expect(shown.next?.before_id).toBe("f");
    expect(ids(withFreshFirstPage(page("abcdef", "f"), page("ab", null)))).toBe("ab");
    expect(ids(withFreshFirstPage(null, page("ab", "b")))).toBe("ab");
  });
});

describe("calling again", () => {
  it.each([
    ["a lead without a patient card", null, "lead-1", "lead"],
    ["a lead who became a patient", "p-1", "lead-1", "people"],
    ["colleagues", null, null, "people"],
  ])("%s", async (_who, patientId, leadId, way) => {
    const actions = { startCall: vi.fn(async () => undefined), startLeadCall: vi.fn(async () => undefined) };
    await callAgain(actions, { userIds: ["u-2"], patientId, leadId });
    if (way === "lead") {
      expect(actions.startLeadCall).toHaveBeenCalledExactlyOnceWith("lead-1");
      expect(actions.startCall).not.toHaveBeenCalled();
    } else {
      expect(actions.startCall).toHaveBeenCalledExactlyOnceWith({ userIds: ["u-2"], patientId });
      expect(actions.startLeadCall).not.toHaveBeenCalled();
    }
  });
});
