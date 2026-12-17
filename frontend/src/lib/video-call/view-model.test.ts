import { describe, expect, it } from "vitest";

import { makeCall, makeSnapshot } from "@/components/video-call/video-call-test-fixtures";

import type { VideoCallParticipant } from "./api";
import {
  absentParticipants,
  callerOf,
  callResetNeeded,
  canAddParticipant,
  canRingAgain,
  otherPartyLabel,
  stillRinging,
} from "./view-model";

// Synthetic people only.
const ME = "u-staff-1";
const INVITED = "2026-12-13T09:00:00Z";

function person(
  id: string,
  name: string,
  state: VideoCallParticipant["state"],
  invitedBy: string | null = "u-anna",
  isStaff = true,
): VideoCallParticipant {
  return {
    user_id: id,
    name,
    role: isStaff ? "patient_manager" : "patient",
    is_staff: isStaff,
    state,
    invited_by: invitedBy,
    invited_at: INVITED,
  };
}

/** Anna started it; Clara is in, Dora was rung, Emil declined, Fritz left. */
const conference = makeCall({
  kind: "group",
  initiator_user_id: "u-anna",
  participants: [
    person("u-anna", "Anna Test", "present", "u-anna"),
    person(ME, "Boris Test", "present"),
    person("u-clara", "Clara Test", "present"),
    person("u-dora", "Dora Test", "invited"),
    person("u-emil", "Emil Test", "declined"),
    person("u-fritz", "Fritz Test", "left"),
  ],
});

describe("callResetNeeded", () => {
  const base = { previousUserId: "u-1", userId: "u-1", wasEnabled: true, enabled: true };

  it("keeps the call while the same person keeps access", () => {
    expect(callResetNeeded(base)).toBe(false);
  });

  it("resets on sign-out and on another account", () => {
    expect(callResetNeeded({ ...base, userId: null })).toBe(true);
    expect(callResetNeeded({ ...base, userId: "u-2" })).toBe(true);
  });

  it("resets when video calls are switched off for the same person", () => {
    expect(callResetNeeded({ ...base, enabled: false })).toBe(true);
  });

  it("does nothing on the first sign-in or when access was never on", () => {
    expect(callResetNeeded({ ...base, previousUserId: null, wasEnabled: false })).toBe(false);
    expect(callResetNeeded({ ...base, wasEnabled: false, enabled: false })).toBe(false);
    expect(callResetNeeded({ ...base, wasEnabled: false })).toBe(false);
  });
});

describe("conference view model", () => {
  it("an_invited_person_is_rung_only_for_two_minutes", () => {
    const joined = Date.parse("2026-12-14T10:00:00Z");
    const call = makeCall({ staff_joined_at: "2026-12-14T10:00:00Z" });
    // Invited with the create, before the staff join: the two minutes count from the join.
    const withCreate = "2026-12-14T09:58:00Z";
    expect(stillRinging(call, withCreate, joined + 120_000)).toBe(true);
    expect(stillRinging(call, withCreate, joined + 120_001)).toBe(false);
    // Added or rung again later (the server's `invited_at`): from that time, also on a fresh page.
    const later = new Date(joined + 550_000).toISOString();
    expect(stillRinging(call, later, joined + 600_000)).toBe(true);
    expect(stillRinging(call, later, joined + 700_000)).toBe(false);
    // Before a staff member is in nothing rings yet, so nothing has run out.
    expect(stillRinging(makeCall({ staff_joined_at: null }), withCreate, joined + 999_999)).toBe(true);
  });

  it("absent_people_are_named_with_their_state", () => {
    expect(absentParticipants(conference, ME)).toEqual([
      { userId: "u-dora", name: "Dora Test", state: "invited", invitedAt: INVITED },
      { userId: "u-emil", name: "Emil Test", state: "declined", invitedAt: INVITED },
      { userId: "u-fritz", name: "Fritz Test", state: "left", invitedAt: INVITED },
    ]);
    // I am never listed, whatever my own state.
    const rung = makeCall({ participants: [person("u-anna", "Anna Test", "present"), person(ME, "Boris Test", "invited")] });
    expect(absentParticipants(rung, ME)).toEqual([]);
  });

  it("an_added_person_is_called_by_the_adder", () => {
    // Clara added me to Anna's call: the card names Clara.
    const added = makeCall({
      kind: "group",
      initiator_user_id: "u-anna",
      participants: [
        person("u-anna", "Anna Test", "present", "u-anna"),
        person("u-clara", "Clara Test", "present", "u-anna"),
        person(ME, "Boris Test", "invited", "u-clara"),
      ],
    });
    expect(callerOf(added, ME)?.name).toBe("Clara Test");

    // Invited by the initiator, or no inviter on record: the initiator.
    expect(callerOf(conference, "u-dora")?.name).toBe("Anna Test");
    const unknown = makeCall({
      initiator_user_id: "u-anna",
      participants: [person("u-anna", "Anna Test", "present", "u-anna"), person(ME, "Boris Test", "invited", null)],
    });
    expect(callerOf(unknown, ME)?.name).toBe("Anna Test");
    expect(callerOf(unknown, null)?.name).toBe("Anna Test");
    // An inviter who is not (any more) in the list: the initiator.
    const gone = makeCall({
      initiator_user_id: "u-anna",
      participants: [person("u-anna", "Anna Test", "present", "u-anna"), person(ME, "Boris Test", "invited", "u-x")],
    });
    expect(callerOf(gone, ME)?.name).toBe("Anna Test");
  });

  it("only_present_staff_may_add_and_only_below_six", () => {
    // Five people without a decline (Emil declined): a sixth may come.
    const connected = makeSnapshot({ phase: "connected", call: conference });
    expect(canAddParticipant(connected, ME, true)).toBe(true);

    expect(canAddParticipant(connected, ME, false)).toBe(false);
    expect(canAddParticipant(makeSnapshot({ phase: "reconnecting", call: conference }), ME, true)).toBe(false);
    expect(canAddParticipant(makeSnapshot({ phase: "prejoin", call: conference }), ME, true)).toBe(false);
    expect(canAddParticipant(makeSnapshot({ phase: "connected", call: null }), ME, true)).toBe(false);
    // Not present myself (the server has not seen me in the room yet).
    expect(canAddParticipant(connected, "u-dora", true)).toBe(false);
    expect(canAddParticipant(connected, null, true)).toBe(false);

    // Six people without a decline: full.
    const full = makeCall({
      ...conference,
      participants: [...conference.participants, person("u-gerd", "Gerd Test", "invited")],
    });
    expect(canAddParticipant(makeSnapshot({ phase: "connected", call: full }), ME, true)).toBe(false);
  });

  it("ring_again_is_offered_for_declined_and_unanswered_people_only", () => {
    // Invited at 09:00 (INVITED), rung by the staff join at 10:00:05.
    const joined = Date.parse(conference.staff_joined_at!);
    const connected = makeSnapshot({ phase: "connected", call: conference });
    const absent = absentParticipants(conference, ME);
    const dora = absent.find((p) => p.userId === "u-dora")!;
    const emil = absent.find((p) => p.userId === "u-emil")!;
    const later = joined + 121_000;

    // Emil declined: waits 30 s from staff_joined_at (GREATEST(invited_at, staff_joined_at)). Dora: once «Без ответа».
    expect(canRingAgain(connected, ME, true, emil, joined + 1_000)).toBe(false);
    expect(canRingAgain(connected, ME, true, emil, joined + 29_999)).toBe(false);
    expect(canRingAgain(connected, ME, true, emil, joined + 30_000)).toBe(true);
    expect(canRingAgain(connected, ME, true, dora, joined + 1_000)).toBe(false);
    expect(canRingAgain(connected, ME, true, dora, later)).toBe(true);

    // Before staff_joined_at is set, nobody can be rung again.
    const noStaffYet = makeSnapshot({ phase: "connected", call: makeCall({ ...conference, staff_joined_at: null }) });
    expect(canRingAgain(noStaffYet, ME, true, emil, later)).toBe(false);

    // Only staff who are in the call themselves.
    expect(canRingAgain(connected, ME, false, emil, later)).toBe(false);
    expect(canRingAgain(makeSnapshot({ phase: "reconnecting", call: conference }), ME, true, emil, later)).toBe(false);
    expect(canRingAgain(connected, "u-dora", true, emil, later)).toBe(false);
    expect(canRingAgain(connected, null, true, emil, later)).toBe(false);

    // Never within 30 s of the last invitation (when invited_at > staff_joined_at).
    const fresh = { ...emil, invitedAt: new Date(later - 29_000).toISOString() };
    expect(canRingAgain(connected, ME, true, fresh, later)).toBe(false);
    expect(canRingAgain(connected, ME, true, { ...fresh, invitedAt: new Date(later - 30_000).toISOString() }, later)).toBe(
      true,
    );

    // The original caller can be rung after a departure, never while present.
    const anna = { userId: "u-anna", name: "Anna Test", state: "invited" as const, invitedAt: INVITED };
    expect(canRingAgain(connected, ME, true, anna, later)).toBe(false);
    expect(canRingAgain(connected, ME, true, { ...anna, state: "left" }, joined + 1)).toBe(true);
    expect(canRingAgain(connected, ME, true, { ...emil, state: "busy" }, joined + 1)).toBe(false);
    expect(canRingAgain(connected, ME, true, { ...emil, state: "busy" }, later)).toBe(true);

    // A decliner back would make a seventh person: not while six have not declined.
    const full = makeCall({
      ...conference,
      participants: [...conference.participants, person("u-gerd", "Gerd Test", "invited")],
    });
    expect(canRingAgain(makeSnapshot({ phase: "connected", call: full }), ME, true, emil, later)).toBe(false);
  });

  it("a_conference_label_is_the_first_present_person_and_the_count", () => {
    const four = makeCall({
      kind: "group",
      participants: [
        person(ME, "Boris Test", "present"),
        person("u-dora", "Dora Test", "invited"),
        person("u-anna", "Anna Test", "present"),
        person("u-clara", "Clara Test", "present"),
        person("u-hans", "Hans Test", "present"),
      ],
    });
    expect(otherPartyLabel(four, ME)).toBe("Anna Test +3");
  });
});
