import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import { refusedUserIds } from "./api";

function refusal(status: number, body: Record<string, unknown> | null) {
  return new ApiRequestError("refused", { status, code: "http_error", body });
}

describe("refusedUserIds", () => {
  it("refused_user_ids_are_read_from_the_refusal", () => {
    const error = refusal(403, {
      error: "Forbidden",
      code: "video_call_invitees_not_allowed",
      message: "You cannot call these people",
      refused_user_ids: ["u-2", "u-5"],
    });
    expect(refusedUserIds(error)).toEqual(["u-2", "u-5"]);

    // Only string entries count.
    expect(
      refusedUserIds(refusal(403, { code: "video_call_invitees_not_allowed", refused_user_ids: ["u-2", 7, null] })),
    ).toEqual(["u-2"]);
  });

  it("any other error gives no ids", () => {
    // Another 403 (no `video_calls.use`), even with a list in it.
    expect(refusedUserIds(refusal(403, { code: "forbidden", refused_user_ids: ["u-2"] }))).toEqual([]);
    // The right code with another status.
    expect(refusedUserIds(refusal(422, { code: "video_call_invitees_not_allowed", refused_user_ids: ["u-2"] }))).toEqual([]);
    // The code without a list.
    expect(refusedUserIds(refusal(403, { code: "video_call_invitees_not_allowed" }))).toEqual([]);
    expect(refusedUserIds(refusal(403, null))).toEqual([]);
    expect(refusedUserIds(new Error("network"))).toEqual([]);
    expect(refusedUserIds(null)).toEqual([]);
    expect(refusedUserIds("video_call_invitees_not_allowed")).toEqual([]);
  });
});
