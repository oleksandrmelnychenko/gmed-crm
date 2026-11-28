import { describe, expect, it } from "vitest";

import {
  batchFailureText,
  conflictDetailText,
  draftConflictDetails,
  existingVisitAt,
  layoutLanes,
  patientTakenSlotStarts,
  coveredSlotStarts,
  batchPayload,
  draftConflicts,
  gridDays,
  gridRangeLabel,
  VISIT_DURATIONS,
  visitDurationLabel,
  gridSlots,
  minutesToTime,
  newDraft,
  timeToMinutes,
  nextDraftNumber,
  plannerDraftStorageKey,
  readStoredPlannerDrafts,
  writeStoredPlannerDrafts,
  STORED_DRAFT_MAX_AGE_MS,
  type BusySlot,
} from "./order-visit-planner";

describe("unsaved grid kept per order (bug 77)", () => {
  const memoryStore = () => {
    const data = new Map<string, string>();
    return {
      data,
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => void data.set(key, value),
      removeItem: (key: string) => void data.delete(key),
    };
  };
  const doctor = { providerId: "p1", providerName: "Klinik", doctorId: "d1", doctorName: "Dr. A" };

  it("keys by viewer and order under the prefix sign-out wipes", () => {
    expect(plannerDraftStorageKey("o1", "u1")).toBe("gmed:secure:u1:v1:visit-plan:o1");
    expect(plannerDraftStorageKey("o1", null)).toBe("gmed:secure:anon:v1:visit-plan:o1");
  });

  it("brings the grid back after a reload and drops it once created", () => {
    const store = memoryStore();
    const key = plannerDraftStorageKey("o1", "u1");
    const drafts = [
      newDraft("draft-3", doctor, "2026-11-20", 9 * 60),
      newDraft("draft-7", doctor, "2026-11-21", 10 * 60),
    ];
    writeStoredPlannerDrafts(store, key, drafts, 1_000);
    expect(readStoredPlannerDrafts(store, key, 2_000)).toEqual(drafts);
    expect(nextDraftNumber(readStoredPlannerDrafts(store, key, 2_000))).toBe(8);
    // Another order sees nothing.
    expect(readStoredPlannerDrafts(store, plannerDraftStorageKey("o2", "u1"), 2_000)).toEqual([]);
    writeStoredPlannerDrafts(store, key, [], 3_000);
    expect(store.data.has(key)).toBe(false);
  });

  it("forgets a stale or broken entry and survives blocked storage", () => {
    const store = memoryStore();
    const key = plannerDraftStorageKey("o1", "u1");
    writeStoredPlannerDrafts(store, key, [newDraft("draft-1", doctor, "2026-11-20", 9 * 60)], 0);
    expect(readStoredPlannerDrafts(store, key, STORED_DRAFT_MAX_AGE_MS + 1)).toEqual([]);
    expect(store.data.has(key)).toBe(false);
    store.setItem(key, JSON.stringify({ savedAt: 1, drafts: [{ key: "x" }] }));
    expect(readStoredPlannerDrafts(store, key, 2)).toEqual([]);
    store.setItem(key, "{not json");
    expect(readStoredPlannerDrafts(store, key, 2)).toEqual([]);
    const fail = () => {
      throw new Error("blocked");
    };
    const blocked = { getItem: fail, setItem: fail, removeItem: fail };
    expect(readStoredPlannerDrafts(blocked, key)).toEqual([]);
    expect(() =>
      writeStoredPlannerDrafts(blocked, key, [newDraft("draft-1", doctor, "2026-11-20", 540)]),
    ).not.toThrow();
    expect(readStoredPlannerDrafts(null, key)).toEqual([]);
  });
});

const mueller = { providerId: "p1", providerName: "Charité", doctorId: "d1", doctorName: "Dr. Müller" };
const schmidt = { providerId: "p2", providerName: "Helios", doctorId: "d2", doctorName: "Dr. Schmidt" };
const mri = { providerId: "p3", providerName: "Radiologie Mitte", doctorId: null, doctorName: null };

function busy(partial: Partial<BusySlot>): BusySlot {
  return {
    id: null,
    date: "2026-11-16",
    time_start: "10:00",
    time_end: "11:00",
    scopes: ["doctor"],
    doctor_id: null,
    interpreter_id: null,
    title: null,
    same_order: false,
    ...partial,
  };
}

describe("order visit planner grid", () => {
  it("lays out 07:00–20:00 in half hours over the Monday-to-Sunday week across a month end", () => {
    const slots = gridSlots();
    expect(minutesToTime(slots[0])).toBe("07:00");
    expect(minutesToTime(slots.at(-1)!)).toBe("19:30");
    // Wednesday 02.12.2026: its week starts on Monday 30.11.
    expect(gridDays("2026-12-02")).toEqual([
      "2026-11-30",
      "2026-12-01",
      "2026-12-02",
      "2026-12-03",
      "2026-12-04",
      "2026-12-05",
      "2026-12-06",
    ]);
    // A Monday and a Sunday stay in their own week.
    expect(gridDays("2026-11-30")[0]).toBe("2026-11-30");
    expect(gridDays("2026-11-29")).toEqual(gridDays("2026-11-23"));
    expect(timeToMinutes("09:30:00")).toBe(570);
    expect(gridRangeLabel(gridDays("2026-11-13"))).toBe("09.11 – 15.11.2026");
    expect(gridRangeLabel(gridDays("2026-12-30"))).toBe("28.12.2026 – 03.01.2027");
    // An operation takes six to eight hours: the long durations read in hours.
    expect(VISIT_DURATIONS.at(-1)).toBe(480);
    expect(VISIT_DURATIONS.map((minutes) => visitDurationLabel(minutes, false))).toEqual([
      "30 мин", "45 мин", "60 мин", "90 мин", "120 мин", "3 ч", "4 ч", "6 ч", "8 ч",
    ]);
    expect(visitDurationLabel(480, true)).toBe("8 Std.");
    expect(timeToMinutes(null)).toBeNull();
  });

  it("a new draft lasts an hour, shortened to end by 20:00, titled after the doctor", () => {
    expect(newDraft("a", mueller, "2026-11-16", 9 * 60)).toMatchObject({
      duration: 60,
      title: "Dr. Müller",
      interpreterNeeded: false,
    });
    expect(newDraft("b", mri, "2026-11-16", 19 * 60 + 30).duration).toBe(30);
    expect(newDraft("c", mri, "2026-11-16", 8 * 60).title).toBe("Radiologie Mitte");
  });
});

describe("coveredSlotStarts", () => {
  it("marks every half hour a taken time or a planned visit touches, so no hint shows through a card", () => {
    const visit = { ...newDraft("a", mueller, "2026-11-17", 12 * 60), duration: 45 };
    const covered = coveredSlotStarts(
      "2026-11-17",
      [busy({ date: "2026-11-17", time_start: "10:00", time_end: "11:00" }), busy({ date: "2026-11-18" })],
      [visit, newDraft("b", schmidt, "2026-11-18", 9 * 60)],
    );
    expect([...covered].map(minutesToTime)).toEqual(["10:00", "10:30", "12:00", "12:30"]);
    expect(covered.has(11 * 60)).toBe(false);
  });
});

describe("draftConflicts", () => {
  it("marks the patient for overlapping drafts and the shared doctor and interpreter", () => {
    const a = { ...newDraft("a", mueller, "2026-11-16", 540), interpreterNeeded: true, interpreterId: "i1" };
    const b = { ...newDraft("b", mueller, "2026-11-16", 570), interpreterNeeded: true, interpreterId: "i1" };
    const c = newDraft("c", schmidt, "2026-11-16", 600); // touches a at 10:00
    const d = newDraft("d", schmidt, "2026-11-17", 570); // other day
    const conflicts = draftConflicts([a, b, c, d], []);
    expect([...conflicts.get("a")!].sort()).toEqual(["doctor", "interpreter", "patient"]);
    expect([...conflicts.get("c")!]).toEqual(["patient"]); // overlaps b (09:30–10:30)
    expect(conflicts.has("d")).toBe(false);
  });

  it("uses the server's taken time only for the same doctor or interpreter", () => {
    const a = newDraft("a", mueller, "2026-11-16", 600);
    const b = newDraft("b", schmidt, "2026-11-17", 600);
    const conflicts = draftConflicts(
      [a, b],
      [
        busy({ doctor_id: "d1" }),
        busy({ doctor_id: "d9", date: "2026-11-17" }),
        busy({ scopes: ["patient"], date: "2026-11-17", time_start: "10:30", time_end: "11:30" }),
      ],
    );
    expect([...conflicts.get("a")!]).toEqual(["doctor"]);
    expect([...conflicts.get("b")!]).toEqual(["patient"]);
  });
});

describe("batchPayload", () => {
  it("sends Berlin wall-clock times and drops the interpreter when none is needed", () => {
    const a = { ...newDraft("a", mueller, "2026-11-16", 540), duration: 45, title: "  Echo  " };
    const b = { ...newDraft("b", mri, "2026-11-16", 840), interpreterNeeded: false, interpreterId: "i1" };
    const c = { ...newDraft("c", schmidt, "2026-11-17", 600), interpreterNeeded: true, interpreterId: "i2" };
    expect(batchPayload([a, b, c], true)).toEqual({
      dry_run: true,
      items: [
        expect.objectContaining({
          provider_id: "p1",
          doctor_id: "d1",
          title: "Echo",
          date: "2026-11-16",
          time_start: "09:00",
          time_end: "09:45",
          interpreter_id: null,
          location: "Charité",
        }),
        expect.objectContaining({ doctor_id: null, interpreter_needed: null, interpreter_id: null }),
        expect.objectContaining({ interpreter_needed: true, interpreter_id: "i2" }),
      ],
    });
  });
});

describe("batchFailureText", () => {
  it("translates refusals instead of showing the server's English", () => {
    expect(
      batchFailureText({ index: 0, code: "conflict", conflicts: { doctor_conflict_count: 1 } }, "ru"),
    ).toBe("Время уже занято (врач)");
    expect(
      batchFailureText({ index: 0, code: "batch_overlap", scopes: ["patient", "interpreter"] }, "de"),
    ).toBe("Überschneidet sich mit einem anderen Termin dieses Plans (Patient, Dolmetscher)");
    expect(batchFailureText({ index: 0, code: "invalid", message: "Doctor does not belong" }, "ru")).not.toMatch(
      /Doctor/,
    );
  });
});

describe("grid drafts of a lead's order", () => {
  it("restores saved lines and drops unreadable ones", async () => {
    const { draftsFromSaved, draftSavePayload } = await import("./order-visit-planner");
    const restored = draftsFromSaved([
      { id: "s1", provider_id: "p1", provider_name: "Charité", doctor_id: "d1", doctor_name: "Dr. Müller",
        title: "Echo", date: "2026-11-20", time_start: "09:00", time_end: "10:30", interpreter_needed: true, interpreter_id: null },
      { id: "s2", provider_id: "p1", provider_name: "Charité", doctor_id: null, doctor_name: null,
        title: "Broken", date: "2026-11-20", time_start: "11:00", time_end: "10:00", interpreter_needed: false, interpreter_id: null },
    ]);
    expect(restored).toHaveLength(1);
    expect(restored[0]).toMatchObject({ start: 540, duration: 90, interpreterNeeded: true, interpreterId: "" });
    expect(draftSavePayload(restored)).toEqual({
      items: [{
        provider_id: "p1", doctor_id: "d1", title: "Echo", date: "2026-11-20", time_start: "09:00", time_end: "10:30",
        interpreter_needed: true, interpreter_id: null, patient_plan_text: null, patient_preparation_note: null,
      }],
    });
  });
});

describe("named conflicts and side-by-side cards (owner remarks 2026-11-14)", () => {
  const checkUp = busy({
    id: "v1", date: "2026-11-17", time_start: "08:00", time_end: "09:00", scopes: ["patient"],
    title: "Check up-Kardiologie", doctor_name: "Herr Ulrich Hölzenbein", provider_name: "Privatpraxis",
  });
  it("names the patient's existing visit, a busy doctor and a clashing plan visit", () => {
    const a = newDraft("a", { ...mueller, doctorId: "d1" }, "2026-11-17", 8 * 60 + 30);
    const b = newDraft("b", schmidt, "2026-11-17", 9 * 60);
    const doctorBusy = busy({ date: "2026-11-17", time_start: "09:30", time_end: "10:00", scopes: ["doctor"], doctor_id: "d2" });
    const details = draftConflictDetails([a, b], [checkUp, doctorBusy]);
    expect(details.get("a")!.map((d) => conflictDetailText(d, "ru"))).toEqual([
      "пациент уже записан на 08:00 Check up-Kardiologie (Herr Ulrich Hölzenbein)",
      "пересекается с 09:00 Dr. Schmidt в плане",
    ]);
    expect(details.get("b")!.map((d) => conflictDetailText(d, "de"))).toEqual([
      "Arzt belegt 09:30–10:00",
      "überschneidet sich mit 08:30 Dr. Müller im Plan",
    ]);
  });

  it("the picker learns the existing visit before anything is placed; its slots are not offered", () => {
    expect(existingVisitAt("2026-11-17", 7 * 60 + 30, 60, [checkUp])?.title).toBe("Check up-Kardiologie");
    expect(existingVisitAt("2026-11-17", 9 * 60, 60, [checkUp])).toBeNull();
    expect([...patientTakenSlotStarts("2026-11-17", [checkUp, busy({ date: "2026-11-17", scopes: ["doctor"] })])].map(minutesToTime))
      .toEqual(["08:00", "08:30"]);
  });

  it("overlapping cards get lanes side by side; separate ones keep the full width", () => {
    const lanes = layoutLanes([
      { id: "existing", start: 600, end: 660 },
      { id: "new", start: 600, end: 690 },
      { id: "later", start: 690, end: 720 },
      { id: "alone", start: 800, end: 830 },
    ]);
    expect(lanes.get("existing")).toEqual({ lane: 0, lanes: 2 });
    expect(lanes.get("new")).toEqual({ lane: 1, lanes: 2 });
    expect(lanes.get("later")).toEqual({ lane: 0, lanes: 1 });
    expect(lanes.get("alone")).toEqual({ lane: 0, lanes: 1 });
  });
});

describe("patient plan texts travel with the visit (fix 63)", () => {
  it("are sent trimmed, empty as null, and come back from a saved draft", async () => {
    const { batchPayload, draftSavePayload, draftsFromSaved, newDraft } = await import("./order-visit-planner");
    const draft = { ...newDraft("a", { providerId: "p", providerName: "P", doctorId: null, doctorName: null }, "2026-11-20", 540),
      patientPlanText: "  Blutabnahme  ", patientPreparationNote: "" };
    expect(batchPayload([draft], false).items[0]).toMatchObject({ patient_plan_text: "Blutabnahme", patient_preparation_note: null });
    expect(draftSavePayload([draft]).items[0]).toMatchObject({ patient_plan_text: "Blutabnahme", patient_preparation_note: null });
    const back = draftsFromSaved([{ id: "s", provider_id: "p", provider_name: "P", doctor_id: null, doctor_name: null, title: "T",
      date: "2026-11-20", time_start: "09:00", time_end: "10:00", interpreter_needed: false, interpreter_id: null,
      patient_plan_text: "Blutabnahme", patient_preparation_note: "Nüchtern" }]);
    expect(back[0]).toMatchObject({ patientPlanText: "Blutabnahme", patientPreparationNote: "Nüchtern" });
  });
});
