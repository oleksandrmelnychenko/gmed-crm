import { describe, expect, it, vi } from "vitest";
import { apiFetch } from "@/lib/api";
import { conferenceTexts, loadConference, mergeConferenceMessages, readConference, sendConferenceMessage } from "./conference-chat";

vi.mock("@/lib/api", () => ({ apiFetch: vi.fn(async () => ({})) }));

describe("conference chat", () => {
  it("deduplicates overlapping pages while keeping server order", () => {
    const row = (seq: number) => ({ seq, sender_id: "test", text: "hello", created_at: "2026-01-01" });
    const merged = mergeConferenceMessages([row(7), row(9)], [row(3), row(7), row(11)]);
    expect(merged.map((m) => m.seq)).toEqual([3, 7, 9, 11]);
    expect(mergeConferenceMessages(merged, [])).toBe(merged);
  });

  it("uses a private non-cached API and keeps the retry id out of the message text", async () => {
    await loadConference("a/b", { after: 0 });
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/a%2Fb/chat?after=0", expect.objectContaining({ cache: "no-store" }));
    await loadConference("a/b", { before: 17 });
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/a%2Fb/chat?before=17", expect.anything());
    await sendConferenceMessage("call", "sample", "request-id");
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/call/chat", {
      method: "POST", body: JSON.stringify({ text: "sample", client_id: "request-id" }),
    });
    await readConference("call", 17);
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/call/chat/read", { method: "POST", body: '{"seq":17}' });
  });

  it("labels the shared audience in every call language", () => {
    for (const lang of ["de", "ru", "en", "es"] as const) {
      expect(conferenceTexts(lang).hint.length).toBeGreaterThan(8);
    }
  });
});
