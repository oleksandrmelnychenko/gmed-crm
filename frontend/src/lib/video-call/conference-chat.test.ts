import { describe, expect, it, vi } from "vitest";
import { apiFetch, apiFetchFile } from "@/lib/api";
import { deleteConferenceFile, loadConferenceFile, sendConferenceFile, conferenceTexts, loadConference, mergeConferenceMessages, readConference, sendConferenceMessage } from "./conference-chat";

vi.mock("@/lib/api", () => ({ apiFetch: vi.fn(async () => ({})), apiFetchFile: vi.fn(async () => ({ blob: new Blob(["photo"]) })) }));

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

  it("sends binary files with stable request ids and downloads only the selected group's message", async () => {
    await sendConferenceFile("a/b", new File(["picture"], "photo.png"), "caption", "retry");
    const [path, options] = vi.mocked(apiFetch).mock.calls.at(-1)!;
    expect(path).toBe("/video-calls/a%2Fb/chat/attachments");
    const data = options?.body as FormData;
    expect(JSON.parse(String(data.get("message")))).toEqual({ text: "caption", client_id: "retry" });
    expect((data.get("file") as File).name).toBe("photo.png");
    expect(await (await loadConferenceFile("a/b", 7)).text()).toBe("photo");
    expect(apiFetchFile).toHaveBeenCalledWith("/video-calls/a%2Fb/chat/attachments/7", expect.objectContaining({ cache: "no-store" }));
  });

  it("removes a file on both sides and preserves its caption through stale history loads", async () => {
    await deleteConferenceFile("a/b", 7);
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/a%2Fb/chat/attachments/7", { method: "DELETE" });
    await loadConference("call", { after: 42, deletedAfter: 0 });
    expect(apiFetch).toHaveBeenLastCalledWith("/video-calls/call/chat?after=42&deleted_after=0", expect.anything());
    const file = { seq: 7, sender_id: "sender", text: "Caption", created_at: "2026-01-01", attachment_filename: "file.pdf", attachment_size: 32 };
    const after = mergeConferenceMessages([file], [], new Set([7]));
    expect(after[0]).toMatchObject({ text: "Caption", attachment_deleted: true, attachment_size: null, attachment_filename: null });
    expect(mergeConferenceMessages(after, [file])).toEqual(after);
    expect(mergeConferenceMessages([], [file], new Set([7]))).toEqual(after);
  });

  it("labels the shared audience in every call language", () => {
    for (const lang of ["de", "ru", "en", "es"] as const) {
      expect(conferenceTexts(lang).hint.length).toBeGreaterThan(8);
    }
  });
});
