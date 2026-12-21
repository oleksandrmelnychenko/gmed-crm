import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { VideoCallDetails, addVideoCallClinicalEntry } from "./api";
import { mergeCallNotes, shiftCursor } from "./call-notes-merge";
import { NOTES_SAVE_AFTER_MS, createCallNotesStore } from "./call-notes-store";

const TARGET = { callId: "call-1", userId: "u-1", name: "Probe Patientin", patientId: "p-1" };

/** A server with the same rule as `PATCH /video-calls/{id}`: an outdated base is refused. */
function setup(initial = "") {
  const server = { notes: initial, failWith: null as unknown };
  const details = () => ({ notes: server.notes || null }) as VideoCallDetails;
  const api = {
    fetchVideoCallDetails: vi.fn(async () => details()),
    updateVideoCallMetadata: vi.fn(async (_id: string, input: { notes?: string | null; notes_base?: string }) => {
      if (server.failWith) throw server.failWith;
      if ((input.notes_base ?? "").trim() !== server.notes) {
        throw Object.assign(new Error("changed"), { status: 409, body: { code: "video_call_notes_changed" } });
      }
      server.notes = (input.notes ?? "").trim();
      return details();
    }),
    addVideoCallClinicalEntry: vi.fn<typeof addVideoCallClinicalEntry>(async () => undefined),
  };
  const store = createCallNotesStore({
    api,
    setTimer: (fn, ms) => setTimeout(fn, ms),
    clearTimer: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
    now: () => Date.now(),
  });
  return { server, api, store };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("mergeCallNotes", () => {
  it("takes a change of one side and keeps both texts where both wrote", () => {
    expect(mergeCallNotes("a\nb", "a\nb\nmine", "a2\nb")).toBe("a2\nb\nmine");
    expect(mergeCallNotes("a", "a\nmine", "a\ntheirs")).toBe("a\nmine\ntheirs");
    expect(mergeCallNotes("", "mine", "theirs")).toBe("mine\ntheirs");
    expect(mergeCallNotes("a\nmine", "a\nmine", "a\nmine\ntheirs")).toBe("a\nmine\ntheirs");
    expect(mergeCallNotes("a", "a\nx", "a\nx")).toBe("a\nx");
  });

  it("keeps the cursor next to the same words", () => {
    expect(shiftCursor("a\nmine", "a\nmine\ntheirs", 6)).toBe(6);
    expect(shiftCursor("a\nmine", "a2\nmine", 6)).toBe(7);
  });
});

describe("call notes store", () => {
  it("links a patient added during the call without reloading or losing a private draft", async () => {
    const { store, api } = setup();
    const staff = { ...TARGET, patientId: null, name: "Staff" };
    await store.open(staff);
    store.setText("draft");
    store.syncCall({ ...TARGET, userId: "other" });
    store.syncCall({ ...TARGET, callId: "another" });
    expect(store.getSnapshot()).toMatchObject(staff);
    store.syncCall(TARGET);
    expect(store.getSnapshot()).toMatchObject({ ...TARGET, text: "draft", save: "unsaved" });
    expect(api.fetchVideoCallDetails).toHaveBeenCalledOnce();
    expect(api.updateVideoCallMetadata).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(NOTES_SAVE_AFTER_MS);
    expect(store.getSnapshot()).toMatchObject({ ...TARGET, text: "draft", save: "saved" });
  });

  it("keeps the patient link when an older load or call snapshot arrives late", async () => {
    const { store, api } = setup();
    const staff = { ...TARGET, patientId: null };
    api.fetchVideoCallDetails.mockResolvedValueOnce({ patient_id: null } as VideoCallDetails);
    const loading = store.open(staff);
    store.syncCall(TARGET);
    await loading;
    expect(store.getSnapshot()?.patientId).toBe(TARGET.patientId);
    store.discard();
    api.fetchVideoCallDetails.mockResolvedValueOnce({ patient_id: TARGET.patientId } as VideoCallDetails);
    await store.open(staff);
    store.syncCall(staff);
    expect(store.getSnapshot()?.patientId).toBe(TARGET.patientId);
  });

  it("repeats a lost record entry under the same id and remembers what was added", async () => {
    const { api, store } = setup("Husten");
    await store.open(TARGET);
    const send = api.addVideoCallClinicalEntry;
    send.mockRejectedValueOnce(new TypeError("offline"));
    await expect(store.addToRecord("complaints", "Husten")).rejects.toThrow("offline");
    expect(store.getSnapshot()?.added).toEqual([]);
    await store.addToRecord("complaints", "Husten");
    await store.addToRecord("complaints", "Husten");
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[1]).toEqual(send.mock.calls[0]);
    await store.addToRecord("diagnosis", "Husten");
    expect(send.mock.calls[2][1]).not.toBe(send.mock.calls[0][1]);
    expect(store.getSnapshot()?.added).toHaveLength(2);

    // Collapsing the window keeps the ticks; closing the notes drops them.
    store.discard();
    await store.open(TARGET);
    expect(store.getSnapshot()?.added).toEqual([]);
  });

  it("saves once after a pause in typing", async () => {
    const { server, api, store } = setup("Alt");
    await store.open(TARGET);
    store.setText("Alt\nN");
    store.setText("Alt\nNeu");
    expect(store.getSnapshot()?.save).toBe("unsaved");
    expect(api.updateVideoCallMetadata).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(NOTES_SAVE_AFTER_MS);
    expect(api.updateVideoCallMetadata).toHaveBeenCalledTimes(1);
    expect(server.notes).toBe("Alt\nNeu");
    expect(store.getSnapshot()?.save).toBe("saved");
  });

  it("does not wait for a pause forever", async () => {
    const { server, store } = setup();
    await store.open(TARGET);
    for (let second = 0; second < 21; second += 1) {
      store.setText(`Zeile ${second}`);
      await vi.advanceTimersByTimeAsync(1_000);
    }
    expect(server.notes).not.toBe("");
  });

  it("merges concurrent edits from the same account", async () => {
    const { server, store } = setup("Alt");
    await store.open(TARGET);
    store.setText("Alt\nMeins");
    server.notes = "Alt\nKollege";
    expect(await store.flush()).toBe(true);
    expect(server.notes).toBe("Alt\nMeins\nKollege");
    expect(store.getSnapshot()?.text).toBe("Alt\nMeins\nKollege");
  });

  it("closing saves first, and a failed save keeps the window and the text", async () => {
    const { server, store } = setup();
    await store.open(TARGET);
    store.setText("Wichtig");
    server.failWith = new TypeError("offline");
    expect(await store.close()).toBe(false);
    expect(store.getSnapshot()).toMatchObject({ text: "Wichtig", save: "failed" });
    // Another call's notes do not push the unsaved text away.
    await store.open({ ...TARGET, callId: "call-2" });
    expect(store.getSnapshot()?.callId).toBe("call-1");
    server.failWith = null;
    expect(await store.close()).toBe(true);
    expect(server.notes).toBe("Wichtig");
    expect(store.getSnapshot()).toBeNull();
  });

  it("saves text typed while a save is running", async () => {
    const { server, store } = setup();
    await store.open(TARGET);
    store.setText("Eins");
    const saving = store.flush();
    store.setText("Eins zwei");
    await saving;
    expect(server.notes).toBe("Eins zwei");
  });

  it("hanging up does not wait for a save that hangs", async () => {
    const { api, store } = setup();
    await store.open(TARGET);
    store.setText("Text");
    api.updateVideoCallMetadata.mockReturnValueOnce(new Promise<never>(() => undefined));
    const done = vi.fn();
    void store.flushWithin(1_500).then(done);
    await vi.advanceTimersByTimeAsync(1_500);
    expect(done).toHaveBeenCalled();
  });

  it("notes that could not be loaded cannot be written over", async () => {
    const { api, store } = setup("Alt");
    api.fetchVideoCallDetails.mockRejectedValueOnce(new TypeError("offline"));
    await store.open(TARGET);
    expect(store.getSnapshot()?.load).toBe("failed");
    store.setText("Neu");
    expect(store.getSnapshot()?.text).toBe("");
    await store.reload();
    expect(store.getSnapshot()).toMatchObject({ load: "ready", text: "Alt" });
  });

  it("clears the last words on close and does not restore the old text on reopen", async () => {
    const { api, store } = setup("old");
    await store.open(TARGET);
    store.setText("");
    expect(await store.close()).toBe(true);
    expect(api.updateVideoCallMetadata).toHaveBeenCalledWith(TARGET.callId, { notes: null, notes_base: "old" });
    await store.open(TARGET);
    expect(store.getSnapshot()?.text).toBe("");
  });

  it("keeps a draft if a clear was not acknowledged instead of looping on close", async () => {
    const { api, store } = setup("old");
    await store.open(TARGET);
    api.updateVideoCallMetadata.mockResolvedValueOnce({ notes: "old" } as VideoCallDetails);
    store.setText("");
    expect(await store.close()).toBe(false);
    expect(store.getSnapshot()).toMatchObject({ save: "failed", text: "" });
    expect(api.updateVideoCallMetadata).toHaveBeenCalledTimes(1);
  });

  it("does not close a reopened window or replace it with an outdated switch", async () => {
    const { store } = setup();
    await store.open(TARGET);
    store.setText("first");
    const closing = store.close();
    const switching = store.open({ ...TARGET, callId: "call-2" });
    await store.open(TARGET);
    await Promise.all([closing, switching]);
    expect(store.getSnapshot()).toMatchObject({ callId: TARGET.callId, text: "first" });
  });

  it("never retries a previous user's save after signing in as someone else", async () => {
    const { api, store } = setup();
    await store.open(TARGET);
    api.updateVideoCallMetadata.mockRejectedValueOnce({ status: 409, body: { code: "video_call_notes_changed" } });
    store.setText("private");
    const switching = store.open({ ...TARGET, callId: "call-2" });
    await store.open({ ...TARGET, userId: "another" });
    await switching;
    expect(store.getSnapshot()).toMatchObject({ userId: "another", callId: TARGET.callId, text: "" });
    expect(api.updateVideoCallMetadata).toHaveBeenCalledTimes(1);
    expect(api.fetchVideoCallDetails).toHaveBeenCalledTimes(2);
  });

  it("closes only after the last edit during a save, including a second click", async () => {
    const { store, server } = setup();
    await store.open(TARGET);
    store.setText("draft");
    const first = store.close();
    store.setText("complete");
    const last = store.close();
    await Promise.all([first, last]);
    expect(server.notes).toBe("complete");
    expect(store.getSnapshot()).toBeNull();
  });
});
