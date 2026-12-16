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
  buildPlannerEstimateItems,
  busyDateWindows,
  busySpanLabel,
  splitAllDayBusy,
  busyWindowEnd,
  dedupeBusySlots,
  draftConflicts,
  draftWithAllDay,
  allDayDraftDuration,
  draftDurationForEnd,
  draftDurationForEndTime,
  draftForStartChange,
  draftSavePayload,
  draftSpan,
  draftSpanLabel,
  draftsFromSaved,
  edgeMarkerLabel,
  estimateDurationMinutes,
  existingVisitLabel,
  gridDaySegment,
  isMultiDayDraft,
  gridDays,
  gridRangeLabel,
  matchDraftEstimateKey,
  VISIT_DURATIONS,
  visitDurationLabel,
  gridSlots,
  minutesToTime,
  newDraft,
  sortDoctorsForEstimateItem,
  timeToMinutes,
  nextDraftNumber,
  plannerDraftStorageKey,
  readStoredPlannerDrafts,
  writeStoredPlannerDrafts,
  STORED_DRAFT_MAX_AGE_MS,
  type BusySlot,
  type SavedVisitDraft,
  allDayPlacement,
  slotRangePlacement,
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
  it("lays out 00:00–24:00 in half hours over the Monday-to-Sunday week across a month end", () => {
    const slots = gridSlots();
    expect(minutesToTime(slots[0])).toBe("00:00");
    expect(minutesToTime(slots.at(-1)!)).toBe("23:30");
    expect(slots).toHaveLength(48);
    expect(gridDays("2026-12-02")).toEqual([
      "2026-11-30",
      "2026-12-01",
      "2026-12-02",
      "2026-12-03",
      "2026-12-04",
      "2026-12-05",
      "2026-12-06",
    ]);
    expect(gridDays("2026-11-30")[0]).toBe("2026-11-30");
    expect(gridDays("2026-11-29")).toEqual(gridDays("2026-11-23"));
    expect(timeToMinutes("09:30:00")).toBe(570);
    expect(gridRangeLabel(gridDays("2026-11-13"))).toBe("09.11 – 15.11.2026");
    expect(gridRangeLabel(gridDays("2026-12-30"))).toBe("28.12.2026 – 03.01.2027");
    expect(VISIT_DURATIONS.at(-1)).toBe(480);
    expect(VISIT_DURATIONS.map((minutes) => visitDurationLabel(minutes, false))).toEqual([
      "30 мин", "45 мин", "60 мин", "90 мин", "120 мин", "3 ч", "4 ч", "6 ч", "8 ч",
    ]);
    expect(visitDurationLabel(480, true)).toBe("8 Std.");
    expect(timeToMinutes(null)).toBeNull();
  });

  it("a new draft lasts an hour, shortened to end the same day, never titled after the doctor", () => {
    expect(newDraft("a", mueller, "2026-11-16", 9 * 60)).toMatchObject({
      duration: 60,
      title: "Charité",
      interpreterNeeded: false,
    });
    expect(newDraft("k", { ...mueller, specialty: "Kardiologie" }, "2026-11-16", 540).title).toBe("Kardiologie");
    expect(newDraft("b", mri, "2026-11-16", 19 * 60 + 30).duration).toBe(60);
    expect(newDraft("b", mri, "2026-11-16", 23 * 60 + 30).duration).toBe(29);
    expect(isMultiDayDraft(newDraft("b", mri, "2026-11-16", 23 * 60 + 30))).toBe(false);
    expect(newDraft("c", mri, "2026-11-16", 8 * 60).title).toBe("Radiologie Mitte");
  });
});

describe("a range dragged in the grid", () => {
  const at = (date: string, start: number) => ({ date, start });
  it("counts both slots, whichever way it was dragged", () => {
    const range = { date: "2026-11-18", start: 600, duration: 90 };
    expect(slotRangePlacement(at("2026-11-18", 600), at("2026-11-18", 660))).toEqual(range);
    expect(slotRangePlacement(at("2026-11-18", 660), at("2026-11-18", 600))).toEqual(range);
  });
  it("runs from the first day's time to the last day's, over the clock change too", () => {
    const placed = slotRangePlacement(at("2026-03-30", 660), at("2026-03-28", 840));
    expect(draftSpan({ ...placed, duration: placed.duration! })).toEqual({
      date: "2026-03-28", end_date: "2026-03-30", time_start: "14:00", time_end: "11:30",
    });
  });
  it("ends the last slot before midnight and marks all-day stays", () => {
    expect(slotRangePlacement(at("2026-11-18", 1380), at("2026-11-18", 1410)).duration).toBe(59);
    const stay = allDayPlacement("2026-11-20", "2026-11-18");
    expect(stay).toMatchObject({ date: "2026-11-18", start: 0, allDay: true });
    expect(draftSpan({ ...stay, duration: stay.duration! }).end_date).toBe("2026-11-20");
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
    const c = newDraft("c", schmidt, "2026-11-16", 600);
    const d = newDraft("d", schmidt, "2026-11-17", 570);
    const conflicts = draftConflicts([a, b, c, d], []);
    expect([...conflicts.get("a")!].sort()).toEqual(["doctor", "interpreter", "patient"]);
    expect([...conflicts.get("c")!]).toEqual(["patient"]);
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
        provider_id: "p1", doctor_id: "d1", title: "Echo", date: "2026-11-20", time_start: "09:00", end_date: null, time_end: "10:30",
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

describe("a visit that ends on a later day", () => {
  const operation = { ...newDraft("op", mueller, "2026-12-01", 20 * 60), duration: 14 * 60, title: "Operation" };
  const sameDay = { ...newDraft("visit", schmidt, "2026-12-01", 9 * 60), duration: 90 };

  it("sends the end day and an end time before the start; a visit of one day sends no end day", () => {
    expect(isMultiDayDraft(operation)).toBe(true);
    expect(isMultiDayDraft(sameDay)).toBe(false);
    expect(draftSpan(operation)).toEqual({
      date: "2026-12-01", end_date: "2026-12-02", time_start: "20:00", time_end: "10:00",
    });
    const payload = batchPayload([operation, sameDay], false);
    expect(payload.items[0]).toMatchObject({
      date: "2026-12-01", time_start: "20:00", end_date: "2026-12-02", time_end: "10:00",
    });
    expect(payload.items[1]).toEqual({
      provider_id: "p2", doctor_id: "d2", title: "Helios", date: "2026-12-01", time_start: "09:00",
      end_date: null, time_end: "10:30", interpreter_needed: null, interpreter_id: null,
      patient_plan_text: null, patient_preparation_note: null, location: "Helios",
    });
    expect(draftSavePayload([operation]).items[0]).toMatchObject({
      date: "2026-12-01", time_start: "20:00", end_date: "2026-12-02", time_end: "10:00",
    });
    const stay = { ...newDraft("stay", mueller, "2026-12-01", 8 * 60), duration: 3 * 24 * 60 + 4 * 60 };
    expect(batchPayload([stay], true).items[0]).toMatchObject({ end_date: "2026-12-04", time_end: "12:00" });
  });

  it("comes back from a saved draft with the same length, also when it ends at midnight", () => {
    const saved = (id: string, overrides: Partial<SavedVisitDraft>): SavedVisitDraft => ({
      id, provider_id: "p1", provider_name: "Charité", doctor_id: "d1", doctor_name: "Dr. Müller", title: "Operation",
      date: "2026-12-01", time_start: "20:00", time_end: "10:00", interpreter_needed: false, interpreter_id: null,
      ...overrides,
    });
    const restored = draftsFromSaved([
      saved("a", { end_date: "2026-12-02" }),
      saved("b", { end_date: "2026-12-02", time_end: "00:00" }),
      saved("c", { end_date: null }),
      saved("d", {}),
      saved("e", { end_date: "2026-11-30" }),
      saved("f", { end_date: "2027-03-01" }),
      saved("g", { end_date: "soon" }),
      saved("h", { end_date: "2026-12-01", time_end: "21:30" }),
    ]);
    expect(restored.map((draft) => [draft.key, draft.start, draft.duration])).toEqual([
      ["saved-a", 1200, 14 * 60],
      ["saved-b", 1200, 4 * 60],
      ["saved-h", 1200, 90],
    ]);
    const again = draftSavePayload(restored).items;
    expect(again.map((item) => [item.date, item.time_start, item.end_date, item.time_end])).toEqual([
      ["2026-12-01", "20:00", "2026-12-02", "10:00"],
      ["2026-12-01", "20:00", "2026-12-02", "00:00"],
      ["2026-12-01", "20:00", null, "21:30"],
    ]);
    expect(draftSavePayload(draftsFromSaved([saved("a", { end_date: "2026-12-02" })]))).toEqual(
      draftSavePayload([{ ...operation, key: "saved-a" }]),
    );
  });

  it("clashes with taken time of the next day, and with another planned visit there", () => {
    const morning = busy({ date: "2026-12-02", time_start: "08:00", time_end: "09:00", doctor_id: "d1" });
    const afterEnd = busy({ date: "2026-12-02", time_start: "10:00", time_end: "11:00", doctor_id: "d1" });
    const otherDoctor = busy({ date: "2026-12-02", time_start: "08:00", time_end: "09:00", doctor_id: "d9" });
    expect([...draftConflicts([operation], [morning]).get("op")!]).toEqual(["doctor"]);
    expect(draftConflicts([operation], [afterEnd, otherDoctor]).has("op")).toBe(false);
    expect(draftConflictDetails([operation], [morning]).get("op")!.map((d) => conflictDetailText(d, "ru"))).toEqual([
      "врач занят 08:00–09:00",
    ]);
    const nextMorning = newDraft("next", schmidt, "2026-12-02", 9 * 60);
    const eveningBefore = newDraft("before", schmidt, "2026-12-01", 18 * 60);
    const conflicts = draftConflicts([operation, nextMorning, eveningBefore], []);
    expect([...conflicts.get("op")!]).toEqual(["patient"]);
    expect([...conflicts.get("next")!]).toEqual(["patient"]);
    expect(conflicts.has("before")).toBe(false);
    expect(
      draftConflictDetails([operation, nextMorning], []).get("next")!.map((d) => conflictDetailText(d, "de")),
    ).toEqual(["überschneidet sich mit 01.12 20:00 Dr. Müller im Plan"]);
  });

  it("taken time that began the day before blocks the morning rows and is named with both days", () => {
    const stay = busy({
      id: "v9", date: "2026-12-01", end_date: "2026-12-02", time_start: "20:00", time_end: "10:00",
      scopes: ["patient"], title: "Operation", doctor_name: "Dr. Müller",
    });
    expect([...patientTakenSlotStarts("2026-12-02", [stay])].map(minutesToTime)).toEqual([
      "00:00", "00:30", "01:00", "01:30", "02:00", "02:30", "03:00", "03:30",
      "04:00", "04:30", "05:00", "05:30", "06:00", "06:30",
      "07:00", "07:30", "08:00", "08:30", "09:00", "09:30",
    ]);
    expect([...patientTakenSlotStarts("2026-12-01", [stay])].map(minutesToTime)).toEqual([
      "20:00", "20:30", "21:00", "21:30", "22:00", "22:30", "23:00", "23:30",
    ]);
    expect(patientTakenSlotStarts("2026-12-01", [stay]).has(19 * 60 + 30)).toBe(false);
    expect(patientTakenSlotStarts("2026-12-03", [stay]).size).toBe(0);
    expect([...coveredSlotStarts("2026-12-02", [stay], [])].map(minutesToTime).at(-1)).toBe("09:30");
    expect(existingVisitAt("2026-12-02", 9 * 60, 60, [stay])?.id).toBe("v9");
    expect(existingVisitAt("2026-12-02", 10 * 60, 60, [stay])).toBeNull();
    expect(existingVisitAt("2026-12-01", 19 * 60 + 30, 60, [stay])?.id).toBe("v9");
    expect(busySpanLabel(stay)).toBe("01.12 20:00 – 02.12 10:00");
    expect(existingVisitLabel(stay)).toBe("01.12 20:00 – 02.12 10:00 Operation (Dr. Müller)");
    const next = newDraft("next", schmidt, "2026-12-02", 9 * 60);
    expect(draftConflictDetails([next], [stay]).get("next")!.map((d) => conflictDetailText(d, "ru"))).toEqual([
      "пациент уже записан на 01.12 20:00 – 02.12 10:00 Operation (Dr. Müller)",
    ]);
    const hospital = busy({ date: "2026-12-01", end_date: "2026-12-03", time_start: null, time_end: null, scopes: ["patient"] });
    for (const day of ["2026-12-01", "2026-12-02", "2026-12-03"]) {
      expect(patientTakenSlotStarts(day, [hospital]).size).toBe(gridSlots().length);
    }
    expect(patientTakenSlotStarts("2026-12-04", [hospital]).size).toBe(0);
    expect(busySpanLabel(hospital)).toBe("01.12 – 03.12");
    expect([...coveredSlotStarts("2026-12-02", [], [operation])].map(minutesToTime)).toEqual([
      "00:00", "00:30", "01:00", "01:30", "02:00", "02:30", "03:00", "03:30",
      "04:00", "04:30", "05:00", "05:30", "06:00", "06:30",
      "07:00", "07:30", "08:00", "08:30", "09:00", "09:30",
    ]);
    expect([...coveredSlotStarts("2026-12-01", [], [operation])].map(minutesToTime)).toEqual([
      "20:00", "20:30", "21:00", "21:30", "22:00", "22:30", "23:00", "23:30",
    ]);
  });

  it("shows on every day it touches across the full 00:00–24:00 grid", () => {
    const span = draftSpan(operation);
    expect(gridDaySegment(span, "2026-12-01")).toEqual({ start: 1200, end: 1440, edge: null, startsHere: true, endsHere: false });
    expect(gridDaySegment(span, "2026-12-02")).toEqual({ start: 0, end: 600, edge: null, startsHere: false, endsHere: true });
    expect(gridDaySegment(span, "2026-12-03")).toBeNull();
    expect(gridDaySegment(span, "2026-11-30")).toBeNull();
    const night = draftSpan({ date: "2026-12-01", start: 22 * 60, duration: 8 * 60 });
    expect(gridDaySegment(night, "2026-12-01")).toMatchObject({ start: 1320, end: 1440, edge: null });
    expect(gridDaySegment(night, "2026-12-02")).toMatchObject({ start: 0, end: 360, edge: null });
    expect(edgeMarkerLabel({ start: 0, end: 360, edge: "top", startsHere: false, endsHere: true }, "de")).toBe("bis 06:00");
    const toMidnight = draftSpan({ date: "2026-12-01", start: 22 * 60, duration: 2 * 60 });
    expect(gridDaySegment(toMidnight, "2026-12-01")).toMatchObject({ start: 1320, end: 1440, edge: null });
    expect(gridDaySegment(toMidnight, "2026-12-02")).toBeNull();
    expect(
      edgeMarkerLabel({ start: 1200, end: 1440, edge: "bottom", startsHere: true, endsHere: false }, "ru"),
    ).toBe("с 20:00");
    const stay = busy({ date: "2026-12-01", end_date: "2026-12-03", time_start: "12:00", time_end: "09:00" });
    expect(gridDaySegment(stay, "2026-12-02")).toMatchObject({ start: 0, end: 1440, edge: null, startsHere: false, endsHere: false });
    expect(gridDaySegment(busy({ time_start: "10:00", time_end: "11:00" }), "2026-11-16")).toMatchObject({ start: 600, end: 660, edge: null });
    expect(gridDaySegment(busy({ time_start: "06:00", time_end: "08:00" }), "2026-11-16")).toMatchObject({ start: 360, end: 480 });
    expect(gridDaySegment(busy({ time_start: "20:30", time_end: "21:00" }), "2026-11-16")).toMatchObject({ start: 1230, end: 1260, edge: null });
    expect(gridDaySegment(busy({ time_start: "05:00", time_end: "06:30" }), "2026-11-16")).toMatchObject({ start: 300, end: 390, edge: null });
    expect(gridDaySegment(busy({ time_start: null, time_end: null }), "2026-11-16")).toMatchObject({ start: 0, end: 1440 });
    expect(draftSpanLabel(operation)).toBe("01.12 20:00 – 02.12 10:00");
    expect(draftSpanLabel(sameDay)).toBe("09:00–10:30");
    expect(busySpanLabel(busy({}))).toBe("10:00–11:00");
  });

  it("the end day and time set the length; a day before the start or over 60 days away is refused", () => {
    const visit = newDraft("a", mueller, "2026-12-01", 10 * 60);
    expect(draftDurationForEnd(visit, "2026-12-02", "")).toEqual({ duration: 25 * 60, problem: null });
    expect(draftDurationForEnd(visit, "2026-12-02", "08:30")).toEqual({ duration: 22 * 60 + 30, problem: null });
    expect(draftDurationForEnd(operation, "2026-12-03", "10:00")).toEqual({ duration: 38 * 60, problem: null });
    expect(draftDurationForEnd(visit, "", "")).toEqual({ duration: 60, problem: null });
    expect(draftDurationForEnd(visit, "2026-12-01", "18:00")).toEqual({ duration: 60, problem: null });
    expect(draftDurationForEnd({ ...operation, start: 23 * 60 + 30 }, "", "")).toEqual({ duration: 29, problem: null });
    expect(draftDurationForEnd(visit, "2026-11-30", "10:00")).toEqual({ duration: null, problem: "end_before_start" });
    expect(draftDurationForEnd(visit, "2027-01-30", "10:00")).toEqual({ duration: 60 * 24 * 60, problem: null });
    expect(draftDurationForEnd(visit, "2027-01-31", "10:00")).toEqual({ duration: null, problem: "span_too_long" });
  });

  it("edits start date/time and end time directly for both single-day and multi-day visits", () => {
    const single = { ...newDraft("s", mueller, "2026-11-24", 12 * 60), duration: 60 };
    expect(draftForStartChange(single, "2026-11-26", "12:00")).toEqual({
      date: "2026-11-26",
      start: 12 * 60,
      duration: 60,
    });
    expect(draftForStartChange(single, "2026-11-24", "12:15")).toEqual({
      date: "2026-11-24",
      start: 12 * 60 + 15,
      duration: 60,
    });
    expect(draftForStartChange(single, "2026-11-24", "23:59")).toBeNull();
    const lateSameDay = draftForStartChange(single, "2026-11-24", "23:58")!;
    expect(lateSameDay).toEqual({ date: "2026-11-24", start: 23 * 60 + 58, duration: 1 });
    expect(isMultiDayDraft(lateSameDay)).toBe(false);
    expect(draftDurationForEndTime(single, "13:45")).toEqual({ duration: 105, problem: null });
    expect(draftDurationForEndTime(single, "12:00")).toEqual({ duration: null, problem: "end_before_start" });
    expect(draftDurationForEndTime(single, "11:30")).toEqual({ duration: null, problem: "end_before_start" });

    const multi = {
      ...newDraft("m", mueller, "2026-11-24", 12 * 60),
      duration: 5 * 24 * 60 + 70,
    };
    const trimmed = draftForStartChange(multi, "2026-11-25", "12:00")!;
    expect(draftSpan(trimmed)).toEqual({
      date: "2026-11-25",
      end_date: "2026-11-29",
      time_start: "12:00",
      time_end: "13:10",
    });
    const earlierStart = draftForStartChange(multi, "2026-11-24", "10:00")!;
    expect(draftSpan(earlierStart)).toEqual({
      date: "2026-11-24",
      end_date: "2026-11-29",
      time_start: "10:00",
      time_end: "13:10",
    });
    const sameDayEnd = draftForStartChange(multi, "2026-11-29", "12:00")!;
    expect(draftSpan(sameDayEnd)).toEqual({
      date: "2026-11-29",
      end_date: null,
      time_start: "12:00",
      time_end: "13:10",
    });
    const shifted = draftForStartChange(multi, "2026-12-01", "12:00")!;
    expect(draftSpan(shifted)).toEqual({
      date: "2026-12-01",
      end_date: "2026-12-06",
      time_start: "12:00",
      time_end: "13:10",
    });
    const earlierEnd = draftDurationForEndTime(multi, "09:30")!;
    expect(earlierEnd).toEqual({ duration: 5 * 24 * 60 - 150, problem: null });
    expect(draftSpan({ ...multi, duration: earlierEnd.duration! })).toEqual({
      date: "2026-11-24",
      end_date: "2026-11-29",
      time_start: "12:00",
      time_end: "09:30",
    });
  });

  it("asks for taken time up to the end of a visit that runs past the week's Sunday", () => {
    const days = gridDays("2026-12-01");
    expect(busyWindowEnd(days, [])).toBe("2026-12-06");
    expect(busyWindowEnd(days, [operation, sameDay])).toBe("2026-12-06");
    const weekend = { ...newDraft("w", mueller, "2026-12-06", 18 * 60), duration: 3 * 24 * 60 };
    expect(busyWindowEnd(days, [weekend])).toBe("2026-12-09");
    expect(busyWindowEnd(gridDays("2026-11-24"), [weekend])).toBe("2026-11-29");
  });

  it("is kept in the browser with its long duration; a broken length is dropped", () => {
    const data = new Map<string, string>();
    const store = {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => void data.set(key, value),
      removeItem: (key: string) => void data.delete(key),
    };
    const stay = { ...newDraft("draft-2", mueller, "2026-12-01", 8 * 60), duration: 60 * 24 * 60 };
    writeStoredPlannerDrafts(store, "k", [operation, stay], 1_000);
    expect(readStoredPlannerDrafts(store, "k", 2_000)).toEqual([operation, stay]);
    writeStoredPlannerDrafts(store, "k", [{ ...stay, duration: 62 * 24 * 60 }], 1_000);
    expect(readStoredPlannerDrafts(store, "k", 2_000)).toEqual([]);
    writeStoredPlannerDrafts(store, "k", [{ ...operation, date: "2026-13-40" }], 1_000);
    expect(readStoredPlannerDrafts(store, "k", 2_000)).toEqual([]);
  });

  it("keeps every busy-slot query within the server's 31-day limit across distant weeks and long stays", () => {
    const week1 = gridDays("2026-12-01");
    const week6 = gridDays("2027-01-05");
    expect(busyDateWindows(week1, [operation])).toEqual([
      { from: "2026-11-30", to: "2026-12-06" },
    ]);
    expect(busyDateWindows(week6, [operation])).toEqual([
      { from: "2026-12-01", to: "2026-12-02" },
      { from: "2027-01-04", to: "2027-01-10" },
    ]);
    const longStay = {
      ...newDraft("stay45", mueller, "2026-12-01", 8 * 60),
      duration: 45 * 24 * 60,
    };
    const windows = busyDateWindows(week1, [longStay]);
    expect(windows).toEqual([
      { from: "2026-11-30", to: "2026-12-31" },
      { from: "2027-01-01", to: "2027-01-15" },
    ]);
    const futureStay = {
      ...newDraft("later", mueller, "2026-12-10", 12 * 60),
      duration: 4 * 24 * 60,
    };
    expect(busyDateWindows(week1, [futureStay])).toEqual([
      { from: "2026-11-30", to: "2026-12-14" },
    ]);
    const dup = busy({ id: "v9", date: "2026-12-31", end_date: "2027-01-02" });
    expect(dedupeBusySlots([dup, { ...dup }])).toHaveLength(1);
  });
});

describe("high-priority estimate queue for the calendar planner", () => {
  const cardioWorkType = {
    id: "wt-cardio",
    name_de: "Kardiologische Untersuchung",
    name_ru: "Обследование кардиолога",
    duration_hours: 2,
    specialization_code: "cardiology",
    specialization_de: "Kardiologie",
    specialization_ru: "Кардиология",
  };
  const mrtWorkType = {
    id: "wt-mrt",
    name_de: "Fremdbildbefundung von MRT-Aufnahmen",
    name_ru: "Оценка снимков МРТ",
    duration_hours: 1,
    specialization_code: "radiology",
    specialization_de: "Radiologie",
    specialization_ru: "Радиология",
  };
  const dermaService = {
    id: "svc-derma",
    description: "Hautkrebsvorsorge",
    quantity: 1,
    status: "planned",
    provider_id: "p-derma",
    provider_name: "Hautzentrum",
    doctor_id: "d-derma",
    doctor_name: "Frau Dr. Schmid",
    doctor_specialty: "Dermatologie",
    source_medical_appointment_id: null,
  };

  it("orders pending estimate items first, then drafts, then scheduled appointments", () => {
    const items = buildPlannerEstimateItems({
      workTypes: [cardioWorkType, mrtWorkType],
      estimateServices: [dermaService],
      appointments: [
        {
          id: "a1",
          title: "Kardiologische Untersuchung",
          appointment_type: "medical",
          status: "confirmed",
          provider_id: "p1",
          doctor_id: "d1",
        },
        {
          id: "a-cancelled",
          title: "Hautkrebsvorsorge",
          appointment_type: "medical",
          status: "cancelled",
          provider_id: "p-derma",
          doctor_id: "d-derma",
        },
      ],
      drafts: [
        {
          ...newDraft("draft-1", mueller, "2026-12-01", 10 * 60),
          title: "Fremdbildbefundung von MRT-Aufnahmen",
        },
      ],
      lang: "ru",
    });

    expect(items.map((item) => [item.key, item.state, item.durationMinutes])).toEqual([
      ["svc:svc-derma", "pending", null],
      ["wt:wt-mrt", "draft", 60],
      ["wt:wt-cardio", "scheduled", 120],
    ]);
    expect(items[0].doctor?.doctorName).toBe("Frau Dr. Schmid");
    expect(items[2].visitTitle).toBe("Kardiologische Untersuchung");
    expect(items[2].label).toBe("Обследование кардиолога");
  });

  it("deduplicates a medical service that matches a work type while inheriting its bound doctor", () => {
    const items = buildPlannerEstimateItems({
      workTypes: [cardioWorkType],
      estimateServices: [
        {
          ...dermaService,
          id: "svc-cardio",
          description: "Kardiologische Untersuchung",
          provider_id: "p1",
          provider_name: "Charité",
          doctor_id: "d1",
          doctor_name: "Dr. Müller",
        },
      ],
      lang: "de",
    });

    expect(items).toHaveLength(1);
    expect(items[0].key).toBe("wt:wt-cardio");
    expect(items[0].doctor?.doctorId).toBe("d1");
  });

  it("prefills title and clamped duration when creating a draft from an estimate item", () => {
    expect(estimateDurationMinutes(2)).toBe(120);
    expect(estimateDurationMinutes(15)).toBe(480);
    expect(estimateDurationMinutes(null)).toBeNull();

    const [cardio] = buildPlannerEstimateItems({ workTypes: [cardioWorkType], lang: "ru" });
    const morning = newDraft("d1", mueller, "2026-12-01", 9 * 60, cardio);
    expect(morning.title).toBe("Kardiologische Untersuchung");
    expect(morning.duration).toBe(120);

    const late = newDraft("d2", mueller, "2026-12-01", 23 * 60, cardio);
    expect(late.duration).toBe(59);

    expect(matchDraftEstimateKey(morning, [cardio])).toBe("wt:wt-cardio");
    expect(matchDraftEstimateKey({ ...morning, title: "Sondertermin" }, [cardio])).toBe("");
  });

  it("prioritizes the estimate's doctor or matching specialty in the doctor picker", () => {
    const cardioDoc = { ...mueller, specialty: "Kardiologie" };
    const [cardio] = buildPlannerEstimateItems({ workTypes: [cardioWorkType], lang: "de" });
    const bySpecialty = sortDoctorsForEstimateItem([schmidt, cardioDoc], cardio);
    expect(bySpecialty.map((entry) => [entry.doctor.doctorId, entry.fromEstimate])).toEqual([
      ["d1", true],
      ["d2", false],
    ]);

    const [derma] = buildPlannerEstimateItems({ estimateServices: [dermaService], lang: "ru" });
    const byBoundDoctor = sortDoctorsForEstimateItem([schmidt, mueller], derma);
    expect(byBoundDoctor[0]).toEqual({
      doctor: expect.objectContaining({ providerId: "p-derma", doctorId: "d-derma" }),
      fromEstimate: true,
    });
  });

  it("supports co-operating additional doctors in drafts, conflicts, saved drafts and visit updates", async () => {
    const {
      draftConflicts,
      draftDoctorsLabel,
      draftFromVisit,
      visitDraftUnchanged,
      visitUpdatePayload,
    } = {
      ...(await import("./order-visit-planner")),
      ...(await import("./order-visit-update")),
    };

    const jointOp = {
      ...newDraft("op-1", mueller, "2026-12-10", 9 * 60),
      duration: 180,
      title: "OP gemeinsam",
      additionalDoctors: [schmidt],
    };
    expect(draftDoctorsLabel(jointOp)).toBe("Dr. Müller, Dr. Schmidt");

    const busyConflicts = draftConflicts([jointOp], [
      {
        id: null,
        date: "2026-12-10",
        time_start: "10:00",
        time_end: "11:00",
        scopes: ["doctor"],
        doctor_id: "d2",
        doctor_ids: ["d2"],
        interpreter_id: null,
        title: null,
        same_order: false,
      },
    ]);
    expect([...(busyConflicts.get("op-1") ?? [])]).toEqual(["doctor"]);

    const batch = batchPayload([jointOp], false);
    expect(batch.items[0].additional_doctors).toEqual([{ provider_id: "p2", doctor_id: "d2" }]);
    const savedPayload = draftSavePayload([jointOp]);
    expect(savedPayload.items[0].additional_doctors).toEqual([{ provider_id: "p2", doctor_id: "d2" }]);

    const restored = draftsFromSaved([
      {
        id: "s1",
        provider_id: "p1",
        provider_name: "Charité",
        doctor_id: "d1",
        doctor_name: "Dr. Müller",
        additional_doctors: [
          {
            provider_id: "p2",
            provider_name: "Helios",
            doctor_id: "d2",
            doctor_name: "Dr. Schmidt",
          },
        ],
        title: "OP gemeinsam",
        date: "2026-12-10",
        time_start: "09:00",
        time_end: "12:00",
        interpreter_needed: false,
        interpreter_id: null,
      },
    ]);
    expect(restored[0].additionalDoctors).toEqual([schmidt]);

    const detail = {
      id: "apt-1",
      title: "OP gemeinsam",
      date: "2026-12-10",
      time_start: "09:00",
      time_end: "12:00",
      type: "medical",
      care_path_kind: "regular",
      status: "planned",
      location: "Charité",
      interpreter_response: null,
      checklist_phase: "preparation",
      patient_id: "pat-1",
      patient_name: "Max Mustermann",
      patient_pid: "P-1",
      provider_id: "p1",
      provider_name: "Charité",
      doctor_id: "d1",
      primary_doctor_name: "Dr. Müller",
      doctor_name: "Dr. Müller, Dr. Schmidt",
      additional_doctors: [
        {
          provider_id: "p2",
          provider_name: "Helios",
          doctor_id: "d2",
          doctor_name: "Dr. Schmidt",
        },
      ],
      owner_user_id: null,
      owner_name: null,
      owner_role: null,
      interpreter_id: null,
      interpreter_name: null,
      recurrence_series_id: null,
      recurrence_frequency: null,
      recurrence_interval: null,
      recurrence_count: null,
      recurrence_until: null,
      recurrence_index: 1,
      recurrence_series_size: 1,
      is_blocked: false,
      category: null,
      preparation_notes: null,
      followup_notes: null,
      notes: null,
      order_id: "ord-1",
      order_number: "O-1",
      recurrence_parent_series_id: null,
      recurrence_split_from_appointment_id: null,
      recurrence_split_from_index: null,
      recurring_scope_preview: [],
      recurring_lineage_history: [],
      created_at: "2026-12-09T00:00:00Z",
    } as const;
    const visitDraft = draftFromVisit(detail);
    expect(visitDraft.doctor.doctorName).toBe("Dr. Müller");
    expect(visitDraft.additionalDoctors).toEqual([schmidt]);
    expect(visitDraftUnchanged(detail, visitDraft)).toBe(true);
    expect(visitUpdatePayload(detail, visitDraft).additional_doctors).toEqual([
      { provider_id: "p2", doctor_id: "d2" },
    ]);
    expect(
      visitUpdatePayload(detail, { ...visitDraft, additionalDoctors: [] }).additional_doctors,
    ).toEqual([]);
  });
});

describe("splitAllDayBusy", () => {
  const base = {
    id: "a1",
    date: "2026-12-10",
    end_date: "2026-12-12",
    time_start: null,
    time_end: null,
    doctor_id: null,
    interpreter_id: null,
    title: "Stationärer Aufenthalt",
    same_order: true,
  };

  it("puts the patient's stay above the day and keeps its doctor's time taken", () => {
    const { timedBusy, allDayBusy } = splitAllDayBusy([
      { ...base, all_day: true, scopes: ["patient"] },
      { ...base, id: "a2", all_day: true, scopes: ["patient", "doctor"], doctor_id: "d1" },
      { ...base, id: "a3", scopes: ["patient"] },
    ]);
    expect(allDayBusy.map((slot) => slot.id)).toEqual(["a1", "a2"]);
    expect(timedBusy.map((slot) => [slot.id, slot.scopes])).toEqual([
      ["a2", ["doctor"]],
      ["a3", ["patient"]],
    ]);
    expect(patientTakenSlotStarts("2026-12-11", timedBusy).size).toBeGreaterThan(0);
    expect(
      patientTakenSlotStarts("2026-12-11", splitAllDayBusy([{ ...base, all_day: true, scopes: ["patient"] }]).timedBusy).size,
    ).toBe(0);
  });
});

describe("a new «Весь день» grid visit (owner 2026-12-10)", () => {
  const stay = {
    ...newDraft("stay", mueller, "2026-12-10", 540),
    ...draftWithAllDay(newDraft("stay", mueller, "2026-12-10", 540), true),
    title: "Stationärer Aufenthalt",
  };
  const longStay = { ...stay, duration: allDayDraftDuration("2026-12-10", "2026-12-12") };

  it("is sent with all_day and without times, as the appointment form sends it", () => {
    const [item, timed] = batchPayload([longStay, newDraft("t", schmidt, "2026-12-11", 600)], false).items;
    expect(item).toMatchObject({ date: "2026-12-10", end_date: "2026-12-12", time_start: null, time_end: null, all_day: true });
    expect(timed).toMatchObject({ time_start: "10:00", time_end: "11:00" });
    expect(timed).not.toHaveProperty("all_day");
  });

  it("frames the patient's other visits but keeps its doctor's time", () => {
    const sameDoctor = newDraft("a", mueller, "2026-12-11", 600);
    const otherDoctor = newDraft("b", schmidt, "2026-12-11", 540);
    const conflicts = draftConflicts([longStay, sameDoctor, otherDoctor], [
      busy({ scopes: ["patient"], date: "2026-12-12", time_start: "09:00", time_end: "10:00" }),
    ]);
    expect([...conflicts.get("stay")!]).toEqual(["doctor"]);
    expect([...conflicts.get("a")!]).toEqual(["doctor"]);
    expect(conflicts.has("b")).toBe(false);
    const details = draftConflictDetails([longStay, otherDoctor], []);
    expect(details.has("stay")).toBe(false);
    expect(coveredSlotStarts("2026-12-11", [], [longStay]).size).toBe(0);
  });

  it("stays all-day in a lead order's saved draft", () => {
    const saved = draftSavePayload([longStay]).items[0];
    expect(saved).toMatchObject({ time_start: null, time_end: null, all_day: true, end_date: "2026-12-12" });
    const [back] = draftsFromSaved([
      { id: "s1", provider_id: mueller.providerId, provider_name: mueller.providerName, doctor_id: mueller.doctorId,
        doctor_name: mueller.doctorName, title: "Stationärer Aufenthalt", date: "2026-12-10", end_date: "2026-12-12",
        time_start: null, time_end: null, all_day: true, interpreter_needed: false, interpreter_id: null },
    ]);
    expect(back).toMatchObject({ allDay: true, start: 0, duration: longStay.duration });
    expect(draftSavePayload([back]).items[0]).toMatchObject({ time_start: null, all_day: true });
  });
});

describe("estimate title index and doctor sorting edge cases", () => {
  it("preserves exact and substring match ordering across repeated indexed lookups", () => {
    const items = buildPlannerEstimateItems({
      workTypes: [
        {
          id: "wt-short",
          name_de: "MRT",
          name_ru: "МРТ",
          specialization_de: "Radiologie",
          specialization_ru: "Радиология",
        },
        {
          id: "wt-broad",
          name_de: "Kardiologische Untersuchung komplett",
          name_ru: "Кардиологическое обследование полное",
          specialization_de: "Kardiologie",
          specialization_ru: "Кардиология",
        },
        {
          id: "wt-narrow",
          name_de: "Kardiologische Untersuchung",
          name_ru: "Кардиологическое обследование",
          specialization_de: "Kardiologie",
          specialization_ru: "Кардиология",
        },
      ],
      lang: "de",
    });

    // Short (< 6 chars) matches only by exact normalized alias in O(1).
    expect(matchDraftEstimateKey({ title: "  MRT ", doctor: mueller }, items)).toBe("wt:wt-short");
    expect(matchDraftEstimateKey({ title: "MR", doctor: mueller }, items)).toBe("");
    // Earlier item matching via >= 6-char substring still wins over later exact match.
    expect(
      matchDraftEstimateKey({ title: "Kardiologische Untersuchung", doctor: mueller }, items),
    ).toBe("wt:wt-broad");
    // Repeated lookups against the same array hit the cached WeakMap index consistently.
    expect(
      matchDraftEstimateKey({ title: "Kardiologische Untersuchung komplett", doctor: mueller }, items),
    ).toBe("wt:wt-broad");
    expect(matchDraftEstimateKey({ title: "", doctor: mueller }, items)).toBe("");
  });

  it("ranks bound doctor without duplication, then same provider, then specialty, preserving tie order", () => {
    const providerPeer = {
      providerId: "p-derma",
      providerName: "Hautklinik",
      doctorId: "d-peer",
      doctorName: "Dr. Peer",
      specialty: "Allgemein",
    };
    const bound = {
      providerId: "p-derma",
      providerName: "Hautklinik",
      doctorId: "d-derma",
      doctorName: "Dr. Derma",
      specialty: "Dermatologie",
    };
    const specialtyMatch = {
      providerId: "p-other",
      providerName: "Other",
      doctorId: "d-spec",
      doctorName: "Dr. Spec",
      specialty: "Dermatologie",
    };

    const [derma] = buildPlannerEstimateItems({
      estimateServices: [
        {
          id: "svc-derma",
          description: "Hautscreening",
          provider_id: "p-derma",
          provider_name: "Hautklinik",
          doctor_id: "d-derma",
          doctor_name: "Dr. Derma",
          doctor_specialty: "Dermatologie",
        },
      ],
      lang: "de",
    });

    const sorted = sortDoctorsForEstimateItem(
      [schmidt, specialtyMatch, providerPeer, bound, mueller],
      { ...derma, specializationCode: "Dermatologie" },
    );
    expect(sorted.map((entry) => [entry.doctor.doctorId, entry.fromEstimate])).toEqual([
      ["d-derma", true],
      ["d-peer", true],
      ["d-spec", true],
      ["d2", false],
      ["d1", false],
    ]);

    expect(sortDoctorsForEstimateItem([schmidt, mueller], null)).toEqual([
      { doctor: schmidt, fromEstimate: false },
      { doctor: mueller, fromEstimate: false },
    ]);
  });
});
