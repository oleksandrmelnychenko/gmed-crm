import { describe, expect, it } from "vitest";

import { videoCallStaffTexts } from "@/lib/video-call/texts";

import { addRefusal } from "./video-call-add-participant";
import { ME, makeCall } from "./video-call-test-fixtures";

/** Synthetic people only: me, an interpreter without the patient, and the patient I try to add. */
const CALL = makeCall({
  kind: "group",
  patient_id: null,
  participants: [
    { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
    { user_id: "u-int", name: "Dora Dolmetsch", role: "interpreter", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
    { user_id: "u-col", name: "Clara Kollegin", role: "billing", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
  ],
});

describe("addRefusal", () => {
  it("a_refusal_about_someone_already_in_the_call_is_named", () => {
    const ru = addRefusal(["u-int"], "u-patient", CALL, videoCallStaffTexts("ru"));
    // The picked person is marked; the participant is named from the call the adder sees.
    expect(ru.refused).toEqual(["u-patient", "u-int"]);
    expect(ru.notice).toBe("Нельзя добавить, пока в звонке: Dora Dolmetsch");

    const two = addRefusal(["u-patient", "u-int", "u-col"], "u-patient", CALL, videoCallStaffTexts("de"));
    expect(two.refused).toEqual(["u-patient", "u-int", "u-col"]);
    expect(two.notice).toBe("Nicht möglich, solange im Anruf: Dora Dolmetsch, Clara Kollegin");
  });

  it("a_refusal_of_only_the_picked_person_needs_no_notice", () => {
    const only = addRefusal(["u-patient"], "u-patient", CALL, videoCallStaffTexts("ru"));
    expect(only).toEqual({ refused: ["u-patient"], notice: null });
    // An id the adder cannot see is never named.
    expect(addRefusal(["u-unknown"], "u-patient", CALL, videoCallStaffTexts("ru")).notice).toBeNull();
  });
});
